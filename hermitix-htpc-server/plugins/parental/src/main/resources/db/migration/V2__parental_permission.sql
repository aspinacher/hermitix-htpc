-- V2__parental_permission.sql（COM-12 · B2 权限种子；设计分册1 §2.4；INSERT IGNORE 幂等惯例 auth V2:2-3 同款）。
-- B2 仅 parental:policy:manage 必需（治理端点族）；rating:manage/usage:read 预置供 B3（分级/使用端点）消费。
-- 授予面=仅 admin（批准提案④：守护人=v1 仅 admin 指派；守护人数据范围=family_child active 关系，端点层判定，
-- 见 ParentalEndpoints.requireManageScope——G16：非管理范围一律 404 不泄露）。
-- 依赖：auth-plugin V1 已建 permissions/role_permissions（Plugin-Dependencies=auth-plugin 保证启动序；
-- parental H2 测试夹具 ParentalH2DataAccess 预建同构表后迁移）。
INSERT IGNORE INTO permissions (name, description) VALUES ('parental:policy:manage', '家长控制策略管理：策略 CRUD/PIN 设改重置');
INSERT IGNORE INTO permissions (name, description) VALUES ('parental:rating:manage', '家长控制分级管理：内容年龄分级设定/清除');
INSERT IGNORE INTO permissions (name, description) VALUES ('parental:usage:read', '家长控制使用报告：查看儿童分域使用聚合');
INSERT IGNORE INTO role_permissions (role_name, permission_name) VALUES ('admin', 'parental:policy:manage');
INSERT IGNORE INTO role_permissions (role_name, permission_name) VALUES ('admin', 'parental:rating:manage');
INSERT IGNORE INTO role_permissions (role_name, permission_name) VALUES ('admin', 'parental:usage:read');
