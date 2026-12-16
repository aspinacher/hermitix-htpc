package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.Map;

/**
 * parental-plugin 配置（命名空间由 ctx.pluginId() 决定；形态对齐 NotificationConfig）。

 * <p>键（批准提案①隐私口径 + 通知 §3.3 清理惯例）：parental.usage-retention-days（默认 90 天）、
 * parental.usage-purge-interval-hours（默认 24，≤0 停用清理调度）。</p>
 */
public final class ParentalConfig {

    private final Map<String, String> settings;

    private ParentalConfig(Map<String, String> settings) {
        this.settings = settings == null ? Map.of() : settings;
    }

    public static ParentalConfig empty() {
        return new ParentalConfig(Map.of());
    }

    public static ParentalConfig load(ConfigService config, String pluginId) {
        return config == null ? empty() : new ParentalConfig(config.namespace(pluginId));
    }

    /** 测试/装配用：直接以键值表构造（包私有——生产路径一律 load 命名空间）。 */
    static ParentalConfig from(Map<String, String> settings) {
        return new ParentalConfig(settings);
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

    /** 使用数据保留期天数（批准提案①：90 天；usage_date < today-本值 的行清理）。 */
    public int usageRetentionDays() {
        return Math.max(1, i("parental.usage-retention-days", 90));
    }

    /** 保留期清理调度间隔（小时；≤0 停用——notification §3.3 同式）。 */
    public int purgeIntervalHours() {
        return i("parental.usage-purge-interval-hours", 24);
    }
}
