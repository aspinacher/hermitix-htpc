-- CP-7 audit-plugin 权限种子：审计查询授予 admin（幂等：主键冲突跳过）
INSERT IGNORE INTO permissions (name, description) VALUES ('audit:read', '审计查询：查看审计事件');
INSERT IGNORE INTO role_permissions (role_name, permission_name) VALUES ('admin', 'audit:read');
