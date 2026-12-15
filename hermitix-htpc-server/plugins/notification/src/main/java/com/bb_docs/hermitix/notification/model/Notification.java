package com.bb_docs.hermitix.notification.model;

import java.time.LocalDateTime;

/**
 * 通知行（notification 表，V1__notification_schema.sql）。
 *
 * <p>语义：user_id 行级隔离（仅本人可见）；severity=critical/normal/info（三级语义，首版仅入库不打断）；
 * dedup_key 为降噪聚合键（§5.3：同键 10 分钟窗口内聚合不新增行）；expires_at 为保留期清理扫描键。
 * 时间列用 LocalDateTime（对齐 vision/docs/storage 回收站域惯例；H2/MySQL 对称墙钟语义）。 */
public record Notification(
        Long id,
        String userId,
        String severity,
        String category,
        String eventType,
        String title,
        String body,
        String payloadJson,
        String dedupKey,
        LocalDateTime readAt,
        LocalDateTime occurredAt,
        LocalDateTime expiresAt) {
}
