-- V1__app_settings.sql：应用级设置持久化（web-console-plugin；history 表 flyway_schema_history_web_console）。
-- key/value 单行形态；当前唯一键 app.title = 界面左上角/浏览器标签页显示的应用标题。
-- 键不存在时代码侧默认「Hermitix HTPC」（AppTitleService.DEFAULT_TITLE）；
-- 本表仅承载管理员修改后的覆盖值（持久化，重启不丢）。
CREATE TABLE app_settings (
    setting_key   VARCHAR(64)  NOT NULL,
    setting_value VARCHAR(255) NOT NULL,
    updated_by    VARCHAR(64)  NULL,
    updated_at    TIMESTAMP    NULL,
    PRIMARY KEY (setting_key)
);
