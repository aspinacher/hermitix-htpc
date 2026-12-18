package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoTrashMapper;
import com.bb_docs.hermitix.vision.model.Photo;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.Duration;
import java.time.Instant;
import java.time.LocalDateTime;
import java.time.ZoneId;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * 照片回收站（VIS-35，FM-VIS-35/G5；M3）：软删 → 30 天保留 → 还原/彻底删/到期自动清理。
 *
 * <p>口径（需求文档优先）：30 天为唯一保留期、不提供配置（05-F4 vision.trash）；还原回原时间线位置、
 * 分类/标签/相册/批注不脱链（FM-VIS-35）→ 软删只翻 deleted_at/purge_after 两列，对象与关联行原样保留
 * （D-VIS-01 处置：服务端补 soft delete + 延迟清理）。「到期才彻底删」约束自动清理；用户显式清空/彻底删
 * 不受保留期限制。回收站操作权限=属主（photo.user_id；不可见=不存在，同 SEC-01 隐私口径）。
 *
 * <p>事件口径（COM-05 B3 更新：sealed 已扩 TrashCreated/TrashPurgeSoon/PurgeCompleted——server-api
 * 一处扩展，总线按类型分发零改动）：软删发 TrashCreated（G5 起点，actor 可路由时，幂等口径=仅首次软删发）；
 * T-1 预警由域侧调度器经 {@link #emitPurgeSoonWarnings()} 发 TrashPurgeSoon（G5「清理前 100% 通知」主路径）；
 * 清空/到期清理在既有逐条 PhotoDeleted（audit 口径不变：本人/system）之外按属主补发 PurgeCompleted
 * （通知侧路由目标=属主；与逐条事件共享 dedup 键收编，不重复计数）。</p>
 */
public final class VisionTrashService {

    private static final Logger LOG = LoggerFactory.getLogger(VisionTrashService.class);

    /** 唯一保留期（FM-VIS-35：30 天；05-F4「30 天为唯一保留期，不提供配置」）。 */
    public static final int RETENTION_DAYS = 30;

    /** 对象删除缝：生产由 VisionStorage 提供（第294轮起按行内 profile 路由）；测试用内存替身。null=存储不可用。 */
    public interface ObjectDeleter {
        void delete(String objectKey);

        /**
         * 第294轮·绑定路由入口：按行内 storage_profile_id 路由删除（空=全局默认）。
         * 默认回落全局缝——既有单参替身（测试/旧调用）语义不变。
         */
        default void delete(String storageProfileId, String objectKey) {
            delete(objectKey);
        }
    }

    private final DataAccess data;
    private final ObjectDeleter deleter;
    /** 事件总线（可空——测试/无事件场景）；仅硬删路径发布。 */
    private final EventBus events;

    public VisionTrashService(DataAccess data, ObjectDeleter deleter) {
        this(data, deleter, null);
    }

    public VisionTrashService(DataAccess data, ObjectDeleter deleter, EventBus events) {
        this.data = Objects.requireNonNull(data, "data");
        this.deleter = deleter;
        this.events = events;
    }

    /**
     * 生产工厂。第294轮·绑定路由：storage 非 null 即提供删除缝——行未绑定且全局降级 → EXTERNAL
     * （现降级口径不变）；行绑定 → 经 storage.ioFor(profile) 路由（全局降级不阻断绑定行清理）。
     * storage 为 null → 无删除缝（彻底删路径将失败，软删/还原不受影响）。
     */
    public static VisionTrashService of(DataAccess data, VisionStorage storage, EventBus events) {
        ObjectDeleter deleter = storage == null ? null : profileAwareDeleter(storage);
        return new VisionTrashService(data, deleter, events);
    }

    /** 第294轮：profile 感知删除缝（未绑定+全局降级=EXTERNAL 现口径；绑定=ioFor 路由）。 */
    private static ObjectDeleter profileAwareDeleter(VisionStorage storage) {
        return new ObjectDeleter() {
            @Override
            public void delete(String objectKey) {
                storage.deleteObject(objectKey);
            }

            @Override
            public void delete(String storageProfileId, String objectKey) {
                if (storageProfileId == null || storageProfileId.isBlank()) {
                    if (storage.isDegraded()) {
                        throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，无法彻底删除");
                    }
                    storage.deleteObject(objectKey);
                } else {
                    storage.ioFor(storageProfileId).deleteObject(objectKey);
                }
            }
        };
    }

    // ---------- 软删（DELETE /api/vision/photo/{id} 改造：硬删 → 进回收站） ----------

    /**
     * 软删 → 回收站元数据（CT-13「软删返回 trash 元数据」）。幂等：对已删照片重复软删返回原元数据。
     * 不触碰对象存储与关联行（还原回原位的前提）。
     */
    public Map<String, Object> trash(String photoId) {
        return trash(photoId, null);
    }

    /**
     * 软删（COM-05 B3：actor 可路由时发布 TrashCreated——G5 起点）。幂等口径不变：仅<b>首次</b>软删
     * 发事件（重复软删返回原元数据，不重复通知）。actorUserId=null（旧调用路径）→ 不发事件。
     */
    public Map<String, Object> trash(String photoId, String actorUserId) {
        PhotoMapper pm = data.mapper(PhotoMapper.class);
        Photo p = pm.findById(photoId);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + photoId);
        }
        LocalDateTime deletedAt = p.getDeletedAt();
        LocalDateTime purgeAfter = p.getPurgeAfter();
        if (deletedAt == null) {
            deletedAt = LocalDateTime.now();
            purgeAfter = deletedAt.plusDays(RETENTION_DAYS);
            data.mapper(PhotoTrashMapper.class).trash(photoId, deletedAt, purgeAfter);
            publishTrashCreated(photoId, p, purgeAfter, actorUserId);
        } else if (purgeAfter == null) {
            // 脏数据兜底（历史行只有 deleted_at）：按保留期补算，不阻断
            purgeAfter = deletedAt.plusDays(RETENTION_DAYS);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("deleted", true);
        out.put("photoId", photoId);
        out.put("deletedAt", deletedAt);
        out.put("purgeAfter", purgeAfter);
        out.put("retentionDays", RETENTION_DAYS);
        return out;
    }

    // ---------- 还原（单张+批量；FM-VIS-35 回原时间线位置、关联不脱链） ----------

    /**
     * 批量还原：行/关联从未删除，清软删列即回原时间线位置。部分成功语义（同 markCategoryPhotos 惯例）：
     * 不存在/未删/非属主一律计入 unknown（不可见=不存在），不中断整批。
     */
    public Map<String, Object> restore(String userId, List<String> photoIds) {
        List<String> ids = photoIds == null ? List.of() : photoIds.stream()
                .filter(Objects::nonNull).map(String::trim).filter(s -> !s.isEmpty()).distinct().toList();
        if (ids.isEmpty()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 photoIds");
        }
        PhotoTrashMapper tm = data.mapper(PhotoTrashMapper.class);
        Map<String, Photo> trashed = new LinkedHashMap<>();
        for (Photo p : tm.findTrashedByIds(ids)) {
            trashed.put(p.getId(), p);
        }
        List<String> restored = new ArrayList<>();
        List<String> unknown = new ArrayList<>();
        for (String id : ids) {
            Photo p = trashed.get(id);
            if (p == null || !userId.equals(p.getUserId())) {
                unknown.add(id);
                continue;
            }
            tm.restore(id);
            restored.add(id);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("restored", restored);
        out.put("unknown", unknown);
        out.put("restoredCount", restored.size());
        return out;
    }

    // ---------- 彻底删除（CT-13「彻底删返 204」；原 VC-18 硬删级联移入此处） ----------

    /** 彻底删除单张（回收站内；仅属主）。对象+行+关联全清；发布 PhotoDeleted。 */
    public void purge(String userId, String photoId) {
        Photo p = data.mapper(PhotoTrashMapper.class).findTrashed(photoId);
        if (p == null || !userId.equals(p.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "回收站中无此照片: " + photoId);
        }
        hardDelete(p);
        publishPhotoDeleted(photoId, userId);
    }

    /** 清空回收站：仅用户本人的已删照片（显式动作，不受 30 天限制——「到期才彻底删」约束自动清理）。 */
    public Map<String, Object> purgeAll(String userId) {
        List<Photo> rows = data.mapper(PhotoTrashMapper.class).listTrashedByUser(userId);
        List<String> purged = new ArrayList<>();
        for (Photo p : rows) {
            hardDelete(p);
            purged.add(p.getId());
        }
        for (String id : purged) {
            publishPhotoDeleted(id, userId);
        }
        // COM-05 B3：清空=用户显式动作 → 按本人补发 PurgeCompleted（与逐条 PhotoDeleted 同 dedup 键收编）
        publishPurgeCompleted(userId, purged);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("purgedCount", purged.size());
        out.put("photoIds", purged);
        return out;
    }

    /**
     * 到期自动清理（FM-VIS-35 异例「到期才彻底删」）：purge_after <= now 的照片彻底删除。
     * 存储不可用时逐张跳过（不删行，防对象孤儿化）；单张失败不阻断整批。
     * 返回 photoIds 供客户端「清理前通知」链（G5：回收站清理前 100% 通知）。
     */
    public Map<String, Object> purgeExpired() {
        List<Photo> expired = data.mapper(PhotoTrashMapper.class).listExpired(LocalDateTime.now());
        List<String> purged = new ArrayList<>();
        int failed = 0;
        if (deleter == null && !expired.isEmpty()) {
            // 存储不可用：批量快速失败（逐张抛异常只会空转，且调度器每日 warn 刷屏）
            Map<String, Object> early = new LinkedHashMap<>();
            early.put("purgedCount", 0);
            early.put("failedCount", expired.size());
            early.put("photoIds", purged);
            return early;
        }
        // COM-05 B3：到期清理为系统动作且跨属主——按属主分组补发 PurgeCompleted（通知路由目标=属主）
        Map<String, List<String>> purgedByOwner = new LinkedHashMap<>();
        for (Photo p : expired) {
            try {
                hardDelete(p);
                purged.add(p.getId());
                if (p.getUserId() != null && !p.getUserId().isBlank()) {
                    purgedByOwner.computeIfAbsent(p.getUserId(), k -> new ArrayList<>()).add(p.getId());
                }
            } catch (RuntimeException failure) {
                failed++;
                LOG.warn("vision 回收站：到期清理失败 photoId={}（{}）", p.getId(), String.valueOf(failure.getMessage()));
            }
        }
        for (String id : purged) {
            publishPhotoDeleted(id, "system");
        }
        for (Map.Entry<String, List<String>> ownerEntry : purgedByOwner.entrySet()) {
            publishPurgeCompleted(ownerEntry.getKey(), ownerEntry.getValue());
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("purgedCount", purged.size());
        out.put("failedCount", failed);
        out.put("photoIds", purged);
        return out;
    }

    // ---------- 工具 ----------

    /**
     * 回收站列表项 DTO（前端「剩余 N 天」倒计时列）；天数向上取整、到期=0。
     * 第295轮·名称批附加字段（只增不减，旧消费面忽略不报错）：name=照片原文件名（object_key 推导，见 nameOf）；
     * albumName/categoryName=相册/分类名聚合列（;; 分隔，null=无链接；仅 listTrashed 填充）。
     */
    public static Map<String, Object> toItem(Photo p, LocalDateTime now) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("photoId", p.getId());
        out.put("name", nameOf(p.getObjectKey()));
        out.put("format", p.getFormat());
        out.put("fileSize", p.getFileSize());
        out.put("width", p.getWidth());
        out.put("height", p.getHeight());
        out.put("takenAt", p.getTakenAt());
        out.put("deletedAt", p.getDeletedAt());
        out.put("purgeAfter", p.getPurgeAfter());
        out.put("daysLeft", daysLeft(p.getPurgeAfter(), now));
        out.put("galleryId", p.getGalleryId());
        out.put("albumName", p.getAlbumNames());
        out.put("categoryName", p.getCategoryNames());
        return out;
    }

    /**
     * 第295轮·回收站 DTO 名称批：从 object_key 推导照片原文件名（真值口径）。
     * vision_photo 无名称列，object_key 是原文件名的唯一持久痕迹：
     * 上传链路 object_key=&lt;目录前缀&gt;&lt;uuid&gt;-&lt;净化后文件名&gt;（VisionUploadService）→ 剥离开头 36 字符 UUID 前缀；
     * 扫描链路 object_key=盘上对象键（VisionScanService，无 UUID 前缀）→ 取最后一段路径即文件名。
     * 无需迁移，存量行全部即时生效。
     */
    public static String nameOf(String objectKey) {
        if (objectKey == null || objectKey.isBlank()) {
            return null;
        }
        String key = objectKey.replace('\\', '/');
        int slash = key.lastIndexOf('/');
        String last = slash >= 0 ? key.substring(slash + 1) : key;
        if (last.length() > 37 && last.charAt(36) == '-' && isUuidShape(last.substring(0, 36))) {
            return last.substring(37);
        }
        return last;
    }

    /** 36 字符 UUID 形状校验（8-4-4-4-12 hex、dash 定距）——区分上传键前缀与普通文件名，防误剥。 */
    private static boolean isUuidShape(String s) {
        for (int i = 0; i < 36; i++) {
            char c = s.charAt(i);
            if (i == 8 || i == 13 || i == 18 || i == 23) {
                if (c != '-') {
                    return false;
                }
            } else if (Character.digit(c, 16) < 0) {
                return false;
            }
        }
        return true;
    }

    /** 剩余天数（向上取整）；已到期或无 purge_after → 0。 */
    public static long daysLeft(LocalDateTime purgeAfter, LocalDateTime now) {
        if (purgeAfter == null || now == null) {
            return 0;
        }
        Duration d = Duration.between(now, purgeAfter);
        if (d.isZero() || d.isNegative()) {
            return 0;
        }
        long days = d.toDays();
        return d.toSeconds() % 86400 == 0 ? days : days + 1;
    }

    /** 硬删级联（原 deletePhoto 端点内联序列）：对象+缩略图 → 批注/分类/标签/相册链接 → 行。 */
    private void hardDelete(Photo p) {
        if (deleter == null) {
            throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，无法彻底删除");
        }
        // 第294轮：按行内 profile 路由删除（空=全局默认；绑定=对应 profile 存储）
        deleter.delete(p.getStorageProfileId(), p.getObjectKey());
        if (p.getThumbKey() != null && !p.getThumbKey().isBlank()) {
            deleter.delete(p.getStorageProfileId(), p.getThumbKey());
        }
        PhotoMapper pm = data.mapper(PhotoMapper.class);
        pm.deleteAnnotationsByPhoto(p.getId());
        pm.deletePhotoLinksByPhoto(p.getId());
        pm.deletePhotoTagLinksByPhoto(p.getId());
        data.mapper(AlbumMapper.class).deleteAlbumLinksByPhoto(p.getId());
        pm.deleteRow(p.getId());
    }

    private void publishPhotoDeleted(String photoId, String actorUserId) {
        if (events != null) {
            events.publish(new ServerEvent.PhotoDeleted(photoId, actorUserId, Instant.now()));
        }
    }

    /**
     * COM-05 B3：软删入站事件（G5 起点）。ownerId=照片属主（通知路由目标）；actor=实际删除操作者。
     * actorUserId 空（旧调用路径，无请求用户语义）→ 不发——事件须可追溯操作者才落通知。
     */
    private void publishTrashCreated(String photoId, Photo owner, LocalDateTime purgeAfter, String actorUserId) {
        if (events == null || actorUserId == null || actorUserId.isBlank()
                || owner.getUserId() == null || owner.getUserId().isBlank()) {
            return;
        }
        events.publish(new ServerEvent.TrashCreated("vision", photoId, owner.getUserId(),
                toInstant(purgeAfter), actorUserId, Instant.now()));
    }

    /** COM-05 B3：清理完成事件（actorUserId=通知路由目标=属主；系统清理的 "system" 语义由逐条 PhotoDeleted 保留）。 */
    private void publishPurgeCompleted(String ownerId, List<String> itemIds) {
        if (events == null || ownerId == null || ownerId.isBlank() || itemIds == null || itemIds.isEmpty()) {
            return;
        }
        events.publish(new ServerEvent.PurgeCompleted("vision", itemIds.size(), List.copyOf(itemIds), ownerId, Instant.now()));
    }

    /**
     * T-1「明日清理」预警（G5「清理前 100% 通知」主路径）：purge_after 落在未来 24h 窗口内的
     * 回收站项逐条发 TrashPurgeSoon（ownerId=照片属主，通知侧不跨域读表即可路由）。
     * 由域侧清理调度器在 purgeExpired 之前调用（VisionPlugin.startTrashPurge）；无事件总线 → 0。
     */
    public int emitPurgeSoonWarnings() {
        if (events == null) {
            return 0;
        }
        LocalDateTime now = LocalDateTime.now();
        List<Photo> soon = data.mapper(PhotoTrashMapper.class).listPurgeSoon(now, now.plusDays(1));
        for (Photo p : soon) {
            if (p.getUserId() == null || p.getUserId().isBlank() || p.getPurgeAfter() == null) {
                continue;
            }
            events.publish(new ServerEvent.TrashPurgeSoon("vision", p.getId(), p.getUserId(),
                    toInstant(p.getPurgeAfter()), Instant.now()));
        }
        return soon.size();
    }

    private static Instant toInstant(LocalDateTime local) {
        return local == null ? null : local.atZone(ZoneId.systemDefault()).toInstant();
    }
}
