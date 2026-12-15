package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.notification.mapper.NotificationMapper;
import com.bb_docs.hermitix.notification.model.Notification;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.locks.ReentrantLock;

/**
 * 通知存储与降噪聚合（设计 §5.3 四条降噪规则的执行体）。
 *
 * <p>关键口径：
 * <ul>
 *   <li><b>聚合原子性</b>：data-plugin 的 mapper 为方法级 autoCommit 会话（inTx 不包裹 mapper 调用，
 *       DeckTransfer 先例注），「查重→插入/更新」跨 mapper 调用无法靠事务收口——本类以单锁串行化
 *       deliver（通知量级低，单锁不反噬；总线虚拟线程异步派发，落库慢不阻塞发布方）；</li>
 *   <li>聚合窗口 10 分钟（§5.3.1，可注入便于测试）：同 user+dedupKey 窗口内已有行 → count 累加/收编，
 *       重渲染 title/body，occurred_at 刷新，复活为未读；</li>
 *   <li>purge 家族收编：PurgeCompleted（AUTHORITATIVE_COUNT）与 PhotoDeleted（INCREMENT）共享键；
 *       先到者建行，后到者按 source 标记跳过/收编，顺序无关收敛到同一计数；</li>
 *   <li>每用户上限（§3.3）：写入时检查，超限先删最旧已读再删最旧未读；</li>
 *   <li>失败隔离：落库失败只记日志返回 null（AuditPlugin:94-98 同口径），不反噬发布方。</li>
 * </ul>
 */
public final class NotificationStore {

    private static final Logger LOG = LoggerFactory.getLogger(NotificationStore.class);
    private static final ObjectMapper JSON = new ObjectMapper();
    /** 保留期清理批次上限（有界工作量，vision PURGE_BATCH 同款）。 */
    static final int RETENTION_BATCH = 500;
    /** 聚合窗口分钟数默认值（设计 §5.3.1）。 */
    static final int DEFAULT_DEDUP_WINDOW_MINUTES = 10;
    private static final String SOURCE_PURGE_COMPLETED = "purge-completed";

    private final DataAccess data;
    private final NotificationConfig cfg;
    private final int dedupWindowMinutes;
    private final ReentrantLock lock = new ReentrantLock();

    public NotificationStore(DataAccess data, NotificationConfig cfg) {
        this(data, cfg, DEFAULT_DEDUP_WINDOW_MINUTES);
    }

    public NotificationStore(DataAccess data, NotificationConfig cfg, int dedupWindowMinutes) {
        this.data = Objects.requireNonNull(data, "data");
        this.cfg = cfg == null ? NotificationConfig.empty() : cfg;
        this.dedupWindowMinutes = dedupWindowMinutes > 0 ? dedupWindowMinutes : DEFAULT_DEDUP_WINDOW_MINUTES;
    }

    // ---------------------------------------------------------------- 事件落库（聚合入口）

    /**
     * 投递一条映射草案：null 草案/userId 空 → 丢弃；dedupKey 非空 → 窗口聚合；否则直插。
     * 返回落库/聚合后的行（id 可能为 null——记录型模型不回填自增键）；失败返回 null。
     */
    public Notification deliver(NotificationMapping.Draft draft) {
        if (draft == null || draft.userId() == null || draft.userId().isBlank()) {
            return null;
        }
        lock.lock();
        try {
            NotificationMapper mapper = data.mapper(NotificationMapper.class);
            LocalDateTime occurredAt = draft.occurredAt() == null ? LocalDateTime.now() : draft.occurredAt();
            LocalDateTime expiresAt = occurredAt.plusDays(cfg.retentionDays());
            if (draft.dedupKey() != null) {
                Notification existing = mapper.findDedupCandidate(draft.userId(), draft.dedupKey(),
                        occurredAt.minusMinutes(dedupWindowMinutes));
                if (existing != null) {
                    return aggregate(mapper, existing, draft, occurredAt, expiresAt);
                }
            }
            enforceCap(mapper, draft.userId());
            int initialCount = draft.merge() == NotificationMapping.Merge.AUTHORITATIVE_COUNT
                    ? intOr(draft.payload().get("count"), 1) : 1;
            Map<String, Object> payload = new LinkedHashMap<>(draft.payload());
            payload.put("count", initialCount);
            if (draft.merge() == NotificationMapping.Merge.AUTHORITATIVE_COUNT) {
                payload.put("source", SOURCE_PURGE_COMPLETED);
            }
            Notification row = new Notification(null, draft.userId(), draft.severity(), draft.category(),
                    draft.eventType(), draft.titleRenderer().apply(initialCount),
                    draft.bodyRenderer() == null ? null : draft.bodyRenderer().apply(initialCount),
                    JSON.writeValueAsString(payload), draft.dedupKey(), null, occurredAt, expiresAt);
            mapper.insert(row);
            return row;
        } catch (Exception failure) {
            // 失败隔离：只记日志（监听器隔离之外的兜底，AuditPlugin 同口径）
            LOG.warn("notification 落库失败（已隔离，不反噬发布方）: {}", String.valueOf(failure.getMessage()));
            return null;
        } finally {
            lock.unlock();
        }
    }

    /** 窗口内聚合：count 按策略收编 + payload 合并 + 重渲染 + 复活为未读。 */
    private Notification aggregate(NotificationMapper mapper, Notification existing,
                                   NotificationMapping.Draft draft, LocalDateTime occurredAt, LocalDateTime expiresAt) throws Exception {
        Map<String, Object> existingPayload = parsePayload(existing.payloadJson());
        String existingSource = str(existingPayload.get("source"));
        int existingCount = intOr(existingPayload.get("count"), 1);
        if (draft.merge() == NotificationMapping.Merge.INCREMENT && SOURCE_PURGE_COMPLETED.equals(existingSource)) {
            // 清理完成已按批次权威计数：同批逐条事件不再重复累加
            return existing;
        }
        int newCount = draft.merge() == NotificationMapping.Merge.AUTHORITATIVE_COUNT
                ? intOr(draft.payload().get("count"), existingCount)
                : existingCount + 1;
        Map<String, Object> merged = mergePayload(existingPayload, draft.payload(), newCount, draft.merge());
        String title = draft.titleRenderer().apply(newCount);
        String body = draft.bodyRenderer() == null ? null : draft.bodyRenderer().apply(newCount);
        mapper.updateAggregated(existing.id(), title, body, JSON.writeValueAsString(merged), occurredAt, expiresAt);
        return mapper.findById(existing.id(), draft.userId());
    }

    /** payload 合并：新事件参数优先 + count 覆盖 + items 累积（去重、上限截断）+ source 语义保持。 */
    @SuppressWarnings("unchecked")
    private Map<String, Object> mergePayload(Map<String, Object> existing, Map<String, Object> incoming,
                                              int newCount, NotificationMapping.Merge merge) {
        Map<String, Object> merged = new LinkedHashMap<>(incoming);
        merged.put("count", newCount);
        List<Object> items = new ArrayList<>();
        boolean truncated = false;
        appendItems(items, existing.get("items"));
        appendItems(items, incoming.get("items"));
        LinkedHashSet<Object> unique = new LinkedHashSet<>(items);
        items = new ArrayList<>(unique);
        if (items.size() > NotificationMapping.ITEM_CAP) {
            items = new ArrayList<>(items.subList(0, NotificationMapping.ITEM_CAP));
            truncated = true;
        }
        if (!items.isEmpty()) {
            merged.put("items", items);
        }
        if (truncated || Boolean.TRUE.equals(existing.get("truncated"))) {
            merged.put("truncated", true);
        }
        if (merge == NotificationMapping.Merge.AUTHORITATIVE_COUNT) {
            merged.put("source", SOURCE_PURGE_COMPLETED);
        } else if (existing.get("source") != null) {
            merged.put("source", existing.get("source"));
        }
        return merged;
    }

    @SuppressWarnings("unchecked")
    private static void appendItems(List<Object> sink, Object maybeItems) {
        if (maybeItems instanceof List<?> list) {
            for (Object item : list) {
                if (item != null) {
                    sink.add(item);
                }
            }
        }
    }

    /** 每用户上限（§3.3）：超限先删最旧已读，再删最旧未读，为新行留位。 */
    private void enforceCap(NotificationMapper mapper, String userId) {
        int max = cfg.maxRowsPerUser();
        long count = mapper.countByUser(userId);
        if (count < max) {
            return;
        }
        long need = count - max + 1;
        int deletedRead = mapper.deleteOldestRead(userId, (int) Math.min(need, RETENTION_BATCH));
        long after = count - deletedRead;
        if (after >= max) {
            mapper.deleteOldestUnread(userId, (int) Math.min(after - max + 1, RETENTION_BATCH));
        }
    }

    // ---------------------------------------------------------------- 保留期清理（§3.3 调度入口）

    /** 清理 expires_at 到期行（有界批量；返回删除数）。调度每日一次，间隔 ≤0 停用（Plugin 侧控制）。 */
    public int purgeExpiredRetention() {
        try {
            NotificationMapper mapper = data.mapper(NotificationMapper.class);
            List<Notification> expired = mapper.selectExpired(LocalDateTime.now(), RETENTION_BATCH);
            int deleted = 0;
            for (Notification row : expired) {
                deleted += mapper.deleteRow(row.id());
            }
            return deleted;
        } catch (Exception failure) {
            LOG.warn("notification 保留期清理失败（下轮重试）: {}", String.valueOf(failure.getMessage()));
            return 0;
        }
    }

    // ---------------------------------------------------------------- 查询 API（B2 端点消费）

    /** 列表：分页+未读过滤；返回 {page,size,total,unreadCount,items}。 */
    public Map<String, Object> list(String userId, boolean unreadOnly, long page, int size) {
        NotificationMapper mapper = data.mapper(NotificationMapper.class);
        long safePage = Math.max(page, 1);
        long offset = (safePage - 1) * size;
        List<Map<String, Object>> items = new ArrayList<>();
        for (Notification row : mapper.selectPage(userId, unreadOnly, offset, size)) {
            items.add(toItem(row));
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("page", safePage);
        out.put("size", size);
        out.put("total", mapper.countAll(userId));
        out.put("unreadCount", mapper.countUnread(userId));
        out.put("items", items);
        return out;
    }

    /** 未读计数（徽标轮询轻量端点）。 */
    public long unreadCount(String userId) {
        return data.mapper(NotificationMapper.class).countUnread(userId);
    }

    /** 全量计数（健康探针）。 */
    public long totalCount() {
        try {
            return data.mapper(NotificationMapper.class).countTotal();
        } catch (Exception failure) {
            return 0;
        }
    }

    /** 已读（幂等：已读再读仍 ok，不改原 read_at）；不存在/非本人 → false（端点转 404）。 */
    public boolean markRead(String userId, long id) {
        NotificationMapper mapper = data.mapper(NotificationMapper.class);
        if (mapper.findById(id, userId) == null) {
            return false;
        }
        mapper.markRead(id, userId, LocalDateTime.now());
        return true;
    }

    /** 全部已读：返回本次实际更新数（仅未读行）。 */
    public int markAllRead(String userId) {
        return data.mapper(NotificationMapper.class).markAllRead(userId, LocalDateTime.now());
    }

    /** 删除单条；不存在/非本人 → false。 */
    public boolean delete(String userId, long id) {
        return data.mapper(NotificationMapper.class).deleteById(id, userId) > 0;
    }

    /** 清空本人全部通知：返回删除数。 */
    public int deleteAll(String userId) {
        return data.mapper(NotificationMapper.class).deleteAll(userId);
    }

    /** 列表项 DTO（设计 §4 形状；payload 解析为对象，前端跳转参数直读）。 */
    private static Map<String, Object> toItem(Notification row) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", row.id());
        out.put("severity", row.severity());
        out.put("category", row.category());
        out.put("eventType", row.eventType());
        out.put("title", row.title());
        out.put("body", row.body());
        out.put("payload", parsePayload(row.payloadJson()));
        out.put("readAt", row.readAt());
        out.put("occurredAt", row.occurredAt());
        return out;
    }

    @SuppressWarnings("unchecked")
    static Map<String, Object> parsePayload(String json) {
        if (json == null || json.isBlank()) {
            return null;
        }
        try {
            return JSON.readValue(json, Map.class);
        } catch (Exception failure) {
            return Map.of("raw", json);
        }
    }

    private static String str(Object value) {
        return value == null ? null : String.valueOf(value);
    }

    private static int intOr(Object value, int def) {
        return value instanceof Number number ? number.intValue() : def;
    }
}
