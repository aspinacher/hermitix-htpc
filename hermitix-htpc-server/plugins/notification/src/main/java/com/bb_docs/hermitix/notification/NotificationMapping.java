package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.server.api.event.ServerEvent;

import java.time.Duration;
import java.time.Instant;
import java.time.LocalDateTime;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.IntFunction;

/**
 * 事件 → 通知映射表（设计 §5.2 全量 + §5.3 降噪规则的纯函数落地）。
 *
 * <p>口径：
 * <ul>
 *   <li>三级语义：critical 打断前台 / normal 入列表 / info 静默入库（首版一律只入库，severity 落字段）；</li>
 *   <li>降噪=dedupKey：同 user+key 10 分钟窗口聚合（Store 执行）；key 形如 {@code <domain>:<动作>:<yyyyMMdd>}；</li>
 *   <li>丢弃规则：PhotoDeleted actor="system"（属主路由不可得——通知侧不跨域读表；属主已由域侧
 *       PurgeCompleted/TrashPurgeSoon 携带 ownerId 覆盖）、UserLoggedIn deviceId="album:" 前缀（相册解锁复用登录）、
 *       PurgeCompleted purgedCount<=0（空批次不打扰）、ConfigChanged/PluginStarted/PluginStopped（默认静默，B5 预留）；</li>
 *   <li>userId 路由目标一律 Principal.userId() 口径（域侧发射时已解析）；</li>
 *   <li>保留期（expires_at）统一由 Store 按配置 notification.retention-days（默认 90 天）计算——
 *       事件自带的 purgeAfter/retentionDays 是回收站业务语义（如 vision 30 天），不是通知保留期。</li>
 * </ul>
 */
public final class NotificationMapping {

    /** 聚合合并策略：INCREMENT=逐事件 +1；AUTHORITATIVE_COUNT=以事件计数为准（清理完成对同批逐条事件的收编）。 */
    public enum Merge { INCREMENT, AUTHORITATIVE_COUNT }

    /**
     * 通知草案（未落库）。userId=null 表示丢弃；dedupKey=null 表示不聚合；
     * title/body 渲染器以聚合后的 count 为输入（聚合时重渲染，§5.3.1）。
     */
    public record Draft(
            String userId,
            String severity,
            String category,
            String eventType,
            String dedupKey,
            LocalDateTime occurredAt,
            Map<String, Object> payload,
            IntFunction<String> titleRenderer,
            IntFunction<String> bodyRenderer,
            Merge merge) {
    }

    private static final DateTimeFormatter DAY_KEY = DateTimeFormatter.ofPattern("yyyyMMdd");
    /** payload items 列表上限（防大批量清理把跳转参数撑爆；截断记 truncated）。 */
    public static final int ITEM_CAP = 100;

    private NotificationMapping() {
    }

    // ---------------------------------------------------------------- 回收站三事件（COM-05 新增）

    /** TrashCreated → 「N 项已入回收站，D 天后清理」（info；ownerId 路由；按天聚合）。 */
    public static Draft from(ServerEvent.TrashCreated event) {
        if (blank(event.ownerId())) {
            return null;
        }
        int retentionDays = retentionDaysOf(event.occurredAt(), event.purgeAfter());
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("itemId", event.itemId());
        payload.put("purgeAfter", iso(event.purgeAfter()));
        payload.put("retentionDays", retentionDays);
        return new Draft(event.ownerId(), "info", event.domain(), "TrashCreated",
                event.domain() + ":trash:" + dayKey(event.occurredAt()),
                toLocal(event.occurredAt()), payload,
                count -> count + " 项已入回收站，" + retentionDays + " 天后清理",
                null, Merge.INCREMENT);
    }

    /** TrashPurgeSoon → 「明日将清理回收站到期项」（normal；G5 主路径；按清理日聚合防重）。 */
    public static Draft from(ServerEvent.TrashPurgeSoon event) {
        if (blank(event.ownerId())) {
            return null;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("itemId", event.itemId());
        payload.put("purgeAfter", iso(event.purgeAfter()));
        return new Draft(event.ownerId(), "normal", event.domain(), "TrashPurgeSoon",
                // dedup 键按「清理日」而非「预警日」：同一清理日的重复预警聚合为一行
                event.domain() + ":purge-soon:" + dayKey(event.purgeAfter()),
                toLocal(event.occurredAt()), payload,
                count -> "明日将清理回收站中 " + count + " 项到期项",
                null, Merge.INCREMENT);
    }

    /**
     * PurgeCompleted → 「N 项已彻底删除」（normal；AUTHORITATIVE_COUNT：对同批逐条 PhotoDeleted 收编，
     * 与后者共享 <domain>:purge:<日> 键不重复计数）。purgedCount<=0 空批次丢弃。
     */
    public static Draft from(ServerEvent.PurgeCompleted event) {
        if (blank(event.actorUserId()) || event.purgedCount() <= 0) {
            return null;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("count", event.purgedCount());
        List<Object> items = cappedItems(event.itemIds());
        payload.put("items", items);
        if (event.itemIds() != null && event.itemIds().size() > ITEM_CAP) {
            payload.put("truncated", true);
        }
        return new Draft(event.actorUserId(), "normal", event.domain(), "PurgeCompleted",
                event.domain() + ":purge:" + dayKey(event.occurredAt()),
                toLocal(event.occurredAt()), payload,
                count -> count + " 项已彻底删除",
                null, Merge.AUTHORITATIVE_COUNT);
    }

    // ---------------------------------------------------------------- 既有事件消费（audit 同源事件流）

    /**
     * PhotoDeleted → 「N 项已彻底删除」（normal；vision:purge:<日> 聚合）。
     * actor="system" 丢弃：通知侧不跨域读表解析属主，系统清理的属主通知由域侧
     * PurgeCompleted（携带属主）与 TrashPurgeSoon（T-1 预警，G5 主路径）覆盖。
     */
    public static Draft from(ServerEvent.PhotoDeleted event) {
        if (blank(event.actorUserId()) || "system".equals(event.actorUserId())) {
            return null;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("photoId", event.photoId());
        return new Draft(event.actorUserId(), "normal", "vision", "PhotoDeleted",
                "vision:purge:" + dayKey(event.occurredAt()),
                toLocal(event.occurredAt()), payload,
                count -> count + " 项已彻底删除",
                null, Merge.INCREMENT);
    }

    /** GalleryDeleted → 「图库已删除」（normal；不聚合——低频独立动作）。 */
    public static Draft from(ServerEvent.GalleryDeleted event) {
        return simpleDelete(event.actorUserId(), "vision", "GalleryDeleted", "图库已删除", "galleryId", event.galleryId(), event.occurredAt());
    }

    /** TagDeleted → 「标签已删除」（normal；不聚合）。 */
    public static Draft from(ServerEvent.TagDeleted event) {
        return simpleDelete(event.actorUserId(), "vision", "TagDeleted", "标签已删除", "tagId", event.tagId(), event.occurredAt());
    }

    /** AlbumDeleted → 「相册已删除」（normal；不聚合）。 */
    public static Draft from(ServerEvent.AlbumDeleted event) {
        return simpleDelete(event.actorUserId(), "vision", "AlbumDeleted", "相册已删除", "albumId", event.albumId(), event.occurredAt());
    }

    /** AlbumPasswordChanged → 设/改=「相册已加密」（info）；取消=「相册密码已取消」（normal，解除保护上调）。 */
    public static Draft from(ServerEvent.AlbumPasswordChanged event) {
        if (blank(event.actorUserId())) {
            return null;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("albumId", event.albumId());
        payload.put("enabled", event.passwordEnabled());
        return new Draft(event.actorUserId(),
                event.passwordEnabled() ? "info" : "normal", "vision", "AlbumPasswordChanged",
                null, toLocal(event.occurredAt()), payload,
                count -> event.passwordEnabled() ? "相册已加密" : "相册密码已取消",
                null, Merge.INCREMENT);
    }

    /**
     * UserLoggedIn → 「新设备登录」（info；首版仅入库）。
     * deviceId="album:" 前缀过滤：vision 相册解锁复用登录事件（设计 §2.3），不是真实登录。
     */
    public static Draft from(ServerEvent.UserLoggedIn event) {
        if (blank(event.userId()) || (event.deviceId() != null && event.deviceId().startsWith("album:"))) {
            return null;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("device", event.deviceId());
        return new Draft(event.userId(), "info", "system", "UserLoggedIn",
                null, toLocal(event.occurredAt()), payload,
                count -> "新设备登录",
                null, Merge.INCREMENT);
    }

    /** MediaUploaded → 「媒体上传完成」（info；按天聚合防上传风暴刷屏）。 */
    public static Draft from(ServerEvent.MediaUploaded event) {
        if (blank(event.userId())) {
            return null;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("objectKey", event.objectKey());
        payload.put("size", event.size());
        return new Draft(event.userId(), "info", "media", "MediaUploaded",
                "media:upload:" + dayKey(event.occurredAt()),
                toLocal(event.occurredAt()), payload,
                count -> count == 1 ? "媒体上传完成" : count + " 个媒体上传完成",
                null, Merge.INCREMENT);
    }

    // ---------------------------------------------------------------- 工具

    private static Draft simpleDelete(String actorUserId, String category, String eventType,
                                       String title, String idField, String idValue, Instant occurredAt) {
        if (blank(actorUserId)) {
            return null;
        }
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put(idField, idValue);
        return new Draft(actorUserId, "normal", category, eventType,
                null, toLocal(occurredAt), payload,
                count -> title, null, Merge.INCREMENT);
    }

    private static List<Object> cappedItems(List<String> itemIds) {
        List<Object> out = new ArrayList<>();
        if (itemIds != null) {
            for (String id : itemIds) {
                if (out.size() >= ITEM_CAP) {
                    break;
                }
                if (id != null && !id.isBlank()) {
                    out.add(id);
                }
            }
        }
        return out;
    }

    /** 保留天数（向上取整，同 VisionTrashService.daysLeft 口径；purgeAfter 缺失 → 0）。 */
    static int retentionDaysOf(Instant at, Instant purgeAfter) {
        if (at == null || purgeAfter == null) {
            return 0;
        }
        Duration d = Duration.between(at, purgeAfter);
        if (d.isZero() || d.isNegative()) {
            return 0;
        }
        long days = d.toDays();
        return d.toSeconds() % 86400 == 0 ? (int) days : (int) days + 1;
    }

    static LocalDateTime toLocal(Instant instant) {
        return instant == null ? LocalDateTime.now() : LocalDateTime.ofInstant(instant, ZoneId.systemDefault());
    }

    /** 日键（系统时区日界）：Instant 无日历字段，须先按时区落到本地日期。 */
    static String dayKey(Instant instant) {
        Instant safe = instant == null ? Instant.now() : instant;
        return DAY_KEY.format(safe.atZone(ZoneId.systemDefault()));
    }

    private static String iso(Instant instant) {
        return instant == null ? null : instant.toString();
    }

    private static boolean blank(String value) {
        return value == null || value.isBlank();
    }
}
