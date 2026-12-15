package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.Map;

/**
 * notification-plugin 配置（命名空间由 ctx.pluginId() 决定；形态对齐 VisionConfig/DocsConfig）。
 *
 * <p>键（设计 §3.3）：notification.retention-days（默认 90 天）、notification.purge-interval-hours
 *（默认 24，≤0 停用清理调度）、notification.max-rows-per-user（默认 2000 行/用户）。 */
public final class NotificationConfig {

    private final Map<String, String> settings;

    private NotificationConfig(Map<String, String> settings) {
        this.settings = settings == null ? Map.of() : settings;
    }

    public static NotificationConfig empty() {
        return new NotificationConfig(Map.of());
    }

    public static NotificationConfig load(ConfigService config, String pluginId) {
        return config == null ? empty() : new NotificationConfig(config.namespace(pluginId));
    }

    /** 测试/装配用：直接以键值表构造（包私有——生产路径一律 load 命名空间）。 */
    static NotificationConfig from(Map<String, String> settings) {
        return new NotificationConfig(settings);
    }

    private String str(String key, String def) {
        String v = settings.get(key);
        return v == null || v.isBlank() ? def : v.trim();
    }

    private int i(String key, int def) {
        try {
            return Integer.parseInt(str(key, String.valueOf(def)).trim());
        } catch (NumberFormatException e) {
            return def;
        }
    }

    /** 保留期天数（expires_at = occurred_at + 本值；默认 90）。 */
    public int retentionDays() {
        return Math.max(1, i("notification.retention-days", 90));
    }

    /** 保留期清理调度间隔（小时；≤0 停用——设计 §3.3）。 */
    public int purgeIntervalHours() {
        return i("notification.purge-interval-hours", 24);
    }

    /** 每用户行数上限（超限先删最旧已读再删最旧未读；写入时顺带检查）。 */
    public int maxRowsPerUser() {
        return Math.max(1, i("notification.max-rows-per-user", 2000));
    }
}
