package com.bb_docs.hermitix.docs.service;

import com.bb_docs.hermitix.docs.mapper.BlockDocMapper;
import com.bb_docs.hermitix.docs.mapper.DocAnnotationMapper;
import com.bb_docs.hermitix.docs.mapper.DocMapper;
import com.bb_docs.hermitix.docs.mapper.DocTrashMapper;
import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.model.DocItem;
import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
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
 * 文档回收站（OFF-25；形态对齐 vision V11 照片软删先例）：软删 → 保留期 → 还原/彻底删/到期自动清理。
 *
 * <p>覆盖两实体族：docs_document（上传文档；彻底删=S3 对象+标签解绑+行+批注级联）与
 * docs_block_doc（块文档；彻底删=行+批注级联，无对象存储依赖）。软删只翻 deleted_at/purge_after
 * 两列，行与关联（标签/批注/版本）原样保留——还原回原位的前提。
 *
 * <p>保留期=docs.trash.retention-days（默认 30 天：PM Q-OFF-1 客户端 30 天口径、服务端待确认，
 * 按任务口径回落 30 天先例；架构卷4/5 tombstone 60 天数字登记为冲突点待终裁——可配置切换）。
 * 「到期才彻底删」约束自动清理；用户显式彻底删/清空不受保留期限制（同 vision 口径）。
 * 权限=属主（不可见=不存在，同 docs 域 deleteDoc 口径）。
 */
public final class DocsTrashService {

    private static final Logger LOG = LoggerFactory.getLogger(DocsTrashService.class);

    /** 回收站列表项 kind 闭集。 */
    public static final String KIND_DOC = "doc";
    public static final String KIND_BLOCK = "block";

    /** 对象删除缝：生产由 DocsStorage::deleteObject 提供；测试用内存替身。null=存储不可用。 */
    public interface ObjectDeleter {
        void delete(String objectKey);
    }

    private final DataAccess data;
    private final ObjectDeleter deleter;
    private final int retentionDays;
    /** COM-05 B3：事件总线（可空=测试/无事件场景）；软删/清理发 TrashCreated/PurgeCompleted。 */
    private final EventBus events;

    public DocsTrashService(DataAccess data, ObjectDeleter deleter, int retentionDays) {
        this(data, deleter, retentionDays, null);
    }

    public DocsTrashService(DataAccess data, ObjectDeleter deleter, int retentionDays, EventBus events) {
        this.data = Objects.requireNonNull(data, "data");
        this.deleter = deleter;
        this.retentionDays = retentionDays > 0 ? retentionDays : 30;
        this.events = events;
    }

    /** 生产工厂：storage 为 null 或降级 → 无删除缝（文档彻底删路径将失败，块文档/软删/还原不受影响）。 */
    public static DocsTrashService of(DataAccess data, DocsStorage storage, DocsConfig cfg) {
        return of(data, storage, cfg, null);
    }

    /** COM-05 B3 工厂：带事件总线（端点经 Ctx.events() 注入）。 */
    public static DocsTrashService of(DataAccess data, DocsStorage storage, DocsConfig cfg, EventBus events) {
        ObjectDeleter deleter = (storage == null || storage.isDegraded()) ? null : storage::deleteObject;
        return new DocsTrashService(data, deleter, cfg == null ? 30 : cfg.trashRetentionDays(), events);
    }

    // ---------- 软删（DELETE /api/docs/{id} 与 /api/docs/block/{id} 改造：硬删 → 进回收站） ----------

    /** 软删上传文档 → 回收站元数据。幂等：对已删文档重复软删返回原元数据。属主校验由调用端点负责。 */
    public Map<String, Object> trashDoc(String docId) {
        return trashDoc(docId, null);
    }

    /**
     * 软删上传文档（COM-05 B3：actor 可路由时发 TrashCreated——G5 起点；仅首次软删发，幂等口径同 vision）。
     */
    public Map<String, Object> trashDoc(String docId, String actorUserId) {
        DocItem d = data.mapper(DocTrashMapper.class).findDoc(docId);
        if (d == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "文档不存在: " + docId);
        }
        LocalDateTime deletedAt = d.getDeletedAt();
        LocalDateTime purgeAfter = d.getPurgeAfter();
        if (deletedAt == null) {
            deletedAt = LocalDateTime.now();
            purgeAfter = deletedAt.plusDays(retentionDays);
            data.mapper(DocTrashMapper.class).trashDoc(docId, deletedAt, purgeAfter);
            publishTrashCreated(docId, d.getUserId(), purgeAfter, actorUserId);
        } else if (purgeAfter == null) {
            // 脏数据兜底（历史行只有 deleted_at）：按保留期补算，不阻断
            purgeAfter = deletedAt.plusDays(retentionDays);
        }
        return trashMetaOut(KIND_DOC, docId, deletedAt, purgeAfter);
    }

    /** 软删块文档 → 回收站元数据。幂等同上。属主校验由调用端点负责。 */
    public Map<String, Object> trashBlock(String blockDocId) {
        return trashBlock(blockDocId, null);
    }

    /** 软删块文档（COM-05 B3：actor 可路由时发 TrashCreated，同 trashDoc 口径）。 */
    public Map<String, Object> trashBlock(String blockDocId, String actorUserId) {
        BlockDoc b = data.mapper(DocTrashMapper.class).findBlock(blockDocId);
        if (b == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "块式文档不存在: " + blockDocId);
        }
        LocalDateTime deletedAt = b.getDeletedAt();
        LocalDateTime purgeAfter = b.getPurgeAfter();
        if (deletedAt == null) {
            deletedAt = LocalDateTime.now();
            purgeAfter = deletedAt.plusDays(retentionDays);
            data.mapper(DocTrashMapper.class).trashBlock(blockDocId, deletedAt, purgeAfter);
            publishTrashCreated(blockDocId, b.getUserId(), purgeAfter, actorUserId);
        } else if (purgeAfter == null) {
            purgeAfter = deletedAt.plusDays(retentionDays);
        }
        return trashMetaOut(KIND_BLOCK, blockDocId, deletedAt, purgeAfter);
    }

    // ---------- 还原（单张+批量；行/关联从未删除，清软删列即回原位） ----------

    /**
     * 批量还原（部分成功语义，同 vision restore 惯例）：不存在/未删/非属主一律计入 unknown
     * （不可见=不存在），不中断整批。id 先按块文档解析、未命中再按上传文档解析（两表 id 均 UUID）。
     */
    public Map<String, Object> restore(String userId, List<String> ids) {
        List<String> uniq = ids == null ? List.of() : ids.stream()
                .filter(Objects::nonNull).map(String::trim).filter(s -> !s.isEmpty()).distinct().toList();
        if (uniq.isEmpty()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 ids");
        }
        DocTrashMapper tm = data.mapper(DocTrashMapper.class);
        List<String> restored = new ArrayList<>();
        List<String> unknown = new ArrayList<>();
        for (String id : uniq) {
            BlockDoc b = tm.findBlock(id);
            if (b != null) {
                if (userId.equals(b.getUserId()) && b.getDeletedAt() != null) {
                    tm.restoreBlock(id);
                    restored.add(id);
                } else {
                    unknown.add(id);
                }
                continue;
            }
            DocItem d = tm.findDoc(id);
            if (d != null && userId.equals(d.getUserId()) && d.getDeletedAt() != null) {
                tm.restoreDoc(id);
                restored.add(id);
            } else {
                unknown.add(id);
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("restored", restored);
        out.put("unknown", unknown);
        out.put("restoredCount", restored.size());
        return out;
    }

    // ---------- 彻底删除（仅回收站内；显式动作不受保留期限制） ----------

    /** 彻底删除单项（上传文档：S3 对象+标签解绑+行+批注级联；块文档：行+批注级联）。非回收站内/非属主 → 404。 */
    public void purge(String userId, String id) {
        DocTrashMapper tm = data.mapper(DocTrashMapper.class);
        BlockDoc b = tm.findBlock(id);
        if (b != null) {
            if (!userId.equals(b.getUserId()) || b.getDeletedAt() == null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "回收站中无此项: " + id);
            }
            purgeBlock(b);
            publishPurgeCompleted(userId, List.of(id));
            return;
        }
        DocItem d = tm.findDoc(id);
        if (d != null) {
            if (!userId.equals(d.getUserId()) || d.getDeletedAt() == null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "回收站中无此项: " + id);
            }
            purgeDoc(d);
            publishPurgeCompleted(userId, List.of(id));
            return;
        }
        throw new ApiException(ErrorCode.NOT_FOUND, "回收站中无此项: " + id);
    }

    /** 清空回收站：仅用户本人的已删项（显式动作，不受保留期限制）。
     *  含文档项而存储不可用 → 动手前快速失败（显式用户动作不做半清——与到期清理的尽力而为口径区分）。 */
    public Map<String, Object> purgeAll(String userId) {
        DocTrashMapper tm = data.mapper(DocTrashMapper.class);
        List<DocItem> docs = tm.listTrashedDocsByUser(userId);
        List<BlockDoc> blocks = tm.listTrashedBlocksByUser(userId);
        if (!docs.isEmpty() && deleter == null) {
            throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，无法彻底删除");
        }
        List<String> purged = new ArrayList<>();
        for (BlockDoc b : blocks) {
            purgeBlock(b);
            purged.add(b.getId());
        }
        for (DocItem d : docs) {
            purgeDoc(d);
            purged.add(d.getId());
        }
        // COM-05 B3：用户显式清空 → 按本人发 PurgeCompleted
        publishPurgeCompleted(userId, purged);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("purgedCount", purged.size());
        out.put("purgedIds", purged);
        return out;
    }

    /**
     * 到期自动清理：deleted_at <= now-保留期 的项彻底删除（「到期才彻底删」约束此路径）。
     * 块文档不依赖存储先行清理；文档依赖对象存储——存储不可用时整批文档计 failed（不逐张抛异常空转，
     * 同 vision 口径），单张失败不阻断整批。同步清理到期批注（docs_annotation.deleted_at 同保留期）。
     */
    public Map<String, Object> purgeExpired() {
        LocalDateTime deadline = LocalDateTime.now().minusDays(retentionDays);
        List<String> purged = new ArrayList<>();
        int failed = 0;
        // COM-05 B3：到期清理为系统动作且跨属主——按属主分组发 PurgeCompleted（通知路由目标=属主）
        Map<String, List<String>> purgedByOwner = new LinkedHashMap<>();
        DocTrashMapper tm = data.mapper(DocTrashMapper.class);
        for (BlockDoc b : tm.listExpiredBlocks(deadline)) {
            try {
                purgeBlock(b);
                purged.add(b.getId());
                trackOwner(purgedByOwner, b.getUserId(), b.getId());
            } catch (RuntimeException failure) {
                failed++;
                LOG.warn("docs 回收站：到期清理块文档失败 id={}（{}）", b.getId(), String.valueOf(failure.getMessage()));
            }
        }
        List<DocItem> docs = tm.listExpiredDocs(deadline);
        if (!docs.isEmpty()) {
            if (deleter == null) {
                failed += docs.size();
            } else {
                for (DocItem d : docs) {
                    try {
                        purgeDoc(d);
                        purged.add(d.getId());
                        trackOwner(purgedByOwner, d.getUserId(), d.getId());
                    } catch (RuntimeException failure) {
                        failed++;
                        LOG.warn("docs 回收站：到期清理文档失败 id={}（{}）", d.getId(), String.valueOf(failure.getMessage()));
                    }
                }
            }
        }
        DocAnnotationMapper am = data.mapper(DocAnnotationMapper.class);
        for (var annotation : am.listExpired(deadline)) {
            try {
                am.deleteRow(annotation.getId());
                purged.add(annotation.getId());
            } catch (RuntimeException failure) {
                failed++;
                LOG.warn("docs 回收站：到期清理批注失败 id={}（{}）", annotation.getId(), String.valueOf(failure.getMessage()));
            }
        }
        // COM-05 B3：按属主补发 PurgeCompleted（到期批注不属用户资源，不发）
        for (Map.Entry<String, List<String>> ownerEntry : purgedByOwner.entrySet()) {
            publishPurgeCompleted(ownerEntry.getKey(), ownerEntry.getValue());
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("purgedCount", purged.size());
        out.put("failedCount", failed);
        out.put("purgedIds", purged);
        return out;
    }

    // ---------- 工具 ----------

    /** 回收站列表项 DTO（前端「剩余 N 天」倒计时列）；天数向上取整、到期=0。 */
    public static Map<String, Object> toTrashItem(String kind, String id, String title, String format,
                                                   Long fileSize, LocalDateTime deletedAt, LocalDateTime purgeAfter,
                                                   LocalDateTime now) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", id);
        out.put("kind", kind);
        out.put("title", title);
        out.put("format", format);
        out.put("fileSize", fileSize);
        out.put("deletedAt", deletedAt);
        out.put("purgeAfter", purgeAfter);
        out.put("daysLeft", daysLeft(purgeAfter, now));
        return out;
    }

    /** 剩余天数（向上取整）；已到期或无 purge_after → 0（同 vision 口径）。 */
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

    /** 软删元数据组装（幂等：已删行返回原时点）。 */
    private Map<String, Object> trashMetaOut(String kind, String id, LocalDateTime deletedAt, LocalDateTime purgeAfter) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", id);
        out.put("kind", kind);
        out.put("deleted", true);
        out.put("deletedAt", deletedAt);
        out.put("purgeAfter", purgeAfter);
        out.put("retentionDays", retentionDays);
        return out;
    }

    private void purgeDoc(DocItem d) {
        if (deleter == null) {
            throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，无法彻底删除");
        }
        deleter.delete(d.getObjectKey());
        data.mapper(DocAnnotationMapper.class).deleteByDocId(d.getId());
        data.mapper(DocMapper.class).deleteTags(d.getId());
        data.mapper(DocMapper.class).delete(d.getId());
    }

    private void purgeBlock(BlockDoc b) {
        data.mapper(DocAnnotationMapper.class).deleteByBlockDocId(b.getId());
        data.mapper(BlockDocMapper.class).delete(b.getId());
    }

    // ---------- COM-05 B3 事件发布 ----------

    /** 软删入站事件（G5 起点）。ownerId=文档属主；actor 空（旧路径）→ 不发。 */
    private void publishTrashCreated(String itemId, String ownerId, LocalDateTime purgeAfter, String actorUserId) {
        if (events == null || actorUserId == null || actorUserId.isBlank()
                || ownerId == null || ownerId.isBlank()) {
            return;
        }
        events.publish(new ServerEvent.TrashCreated("docs", itemId, ownerId,
                toInstant(purgeAfter), actorUserId, Instant.now()));
    }

    /** 清理完成事件（actorUserId=通知路由目标：用户动作=本人；系统到期清理=属主）。 */
    private void publishPurgeCompleted(String ownerId, List<String> itemIds) {
        if (events == null || ownerId == null || ownerId.isBlank() || itemIds == null || itemIds.isEmpty()) {
            return;
        }
        events.publish(new ServerEvent.PurgeCompleted("docs", itemIds.size(), List.copyOf(itemIds), ownerId, Instant.now()));
    }

    private static void trackOwner(Map<String, List<String>> byOwner, String ownerId, String itemId) {
        if (ownerId != null && !ownerId.isBlank()) {
            byOwner.computeIfAbsent(ownerId, k -> new ArrayList<>()).add(itemId);
        }
    }

    private static Instant toInstant(LocalDateTime local) {
        return local == null ? null : local.atZone(ZoneId.systemDefault()).toInstant();
    }
}
