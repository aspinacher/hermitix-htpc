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
 * <p>事件口径：ServerEvent 为 sealed（新增事件须改 server-api，越出本插件范围）——软删不发事件；
 * 仅真实硬删（彻底删/清空/到期清理）发布既有 PhotoDeleted（audit 消费）。</p>
 */
public final class VisionTrashService {

    private static final Logger LOG = LoggerFactory.getLogger(VisionTrashService.class);

    /** 唯一保留期（FM-VIS-35：30 天；05-F4「30 天为唯一保留期，不提供配置」）。 */
    public static final int RETENTION_DAYS = 30;

    /** 对象删除缝：生产由 VisionStorage::deleteObject 提供；测试用内存替身。null=存储不可用。 */
    public interface ObjectDeleter {
        void delete(String objectKey);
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

    /** 生产工厂：storage 为 null 或降级 → 无删除缝（彻底删路径将失败，软删/还原不受影响）。 */
    public static VisionTrashService of(DataAccess data, VisionStorage storage, EventBus events) {
        ObjectDeleter deleter = (storage == null || storage.isDegraded()) ? null : storage::deleteObject;
        return new VisionTrashService(data, deleter, events);
    }

    // ---------- 软删（DELETE /api/vision/photo/{id} 改造：硬删 → 进回收站） ----------

    /**
     * 软删 → 回收站元数据（CT-13「软删返回 trash 元数据」）。幂等：对已删照片重复软删返回原元数据。
     * 不触碰对象存储与关联行（还原回原位的前提）。
     */
    public Map<String, Object> trash(String photoId) {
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
        for (Photo p : expired) {
            try {
                hardDelete(p);
                purged.add(p.getId());
            } catch (RuntimeException failure) {
                failed++;
                LOG.warn("vision 回收站：到期清理失败 photoId={}（{}）", p.getId(), String.valueOf(failure.getMessage()));
            }
        }
        for (String id : purged) {
            publishPhotoDeleted(id, "system");
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("purgedCount", purged.size());
        out.put("failedCount", failed);
        out.put("photoIds", purged);
        return out;
    }

    // ---------- 工具 ----------

    /** 回收站列表项 DTO（前端「剩余 N 天」倒计时列）；天数向上取整、到期=0。 */
    public static Map<String, Object> toItem(Photo p, LocalDateTime now) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("photoId", p.getId());
        out.put("format", p.getFormat());
        out.put("fileSize", p.getFileSize());
        out.put("width", p.getWidth());
        out.put("height", p.getHeight());
        out.put("takenAt", p.getTakenAt());
        out.put("deletedAt", p.getDeletedAt());
        out.put("purgeAfter", p.getPurgeAfter());
        out.put("daysLeft", daysLeft(p.getPurgeAfter(), now));
        out.put("galleryId", p.getGalleryId());
        return out;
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
        deleter.delete(p.getObjectKey());
        if (p.getThumbKey() != null && !p.getThumbKey().isBlank()) {
            deleter.delete(p.getThumbKey());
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
}
