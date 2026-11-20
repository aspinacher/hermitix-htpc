-- CP-7 audit：审计事件表（hermitix_server 库；插件独立 history 表）
CREATE TABLE IF NOT EXISTS hermitix_server.audit_events (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    event_type VARCHAR(64) NOT NULL,
    actor_user_id VARCHAR(64) NULL,
    detail_json TEXT NULL,
    occurred_at DATETIME(6) NOT NULL,
    INDEX idx_audit_occurred (occurred_at),
    INDEX idx_audit_type (event_type, occurred_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
