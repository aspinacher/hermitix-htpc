package com.bb_docs.hermitix.audit.model;

import java.time.Instant;

/** 审计事件行（hermitix_server.audit_events）。 */
public record AuditEvent(
        Long id,
        String eventType,
        String actorUserId,
        String detailJson,
        Instant occurredAt) {
}
