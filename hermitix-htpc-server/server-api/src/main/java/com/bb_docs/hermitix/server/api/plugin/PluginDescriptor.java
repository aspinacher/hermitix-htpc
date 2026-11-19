package com.bb_docs.hermitix.server.api.plugin;

import java.util.ArrayList;
import java.util.List;
import java.util.Properties;

/**
 * 插件描述符（MANIFEST.MF / plugin.properties 的解析结果）。
 * 字段对齐 PF4J/Jenkins 通行做法：id/class/version/provider/dependencies/platformVersion。
 */
public record PluginDescriptor(
        String id,
        String className,
        String version,
        String provider,
        List<Dependency> dependencies,
        String platformVersion) {

    /** 插件间依赖：被依赖插件 id + 最低版本。 */
    public record Dependency(String pluginId, String minVersion) {
        public static Dependency parse(String spec) {
            // 形如 auth-plugin@>=1.0.0 或 auth-plugin@1.0.0
            String[] parts = spec.split("@", 2);
            String min = parts.length > 1 ? parts[1].replace(">=", "").trim() : "0";
            return new Dependency(parts[0].trim(), min);
        }
    }

    public static PluginDescriptor from(Properties p) {
        List<Dependency> deps = new ArrayList<>();
        String raw = p.getProperty("Plugin-Dependencies", p.getProperty("plugin.dependencies", ""));
        for (String token : raw.split(",")) {
            if (!token.isBlank()) {
                deps.add(Dependency.parse(token));
            }
        }
        return new PluginDescriptor(
                p.getProperty("Plugin-Id", p.getProperty("plugin.id")),
                p.getProperty("Plugin-Class", p.getProperty("plugin.class")),
                p.getProperty("Plugin-Version", p.getProperty("plugin.version")),
                p.getProperty("Plugin-Provider", p.getProperty("plugin.provider", "bb_docs")),
                deps,
                p.getProperty("Plugin-Platform-Version", p.getProperty("plugin.platform-version", "1.0.0")));
    }

    /** 平台版本协商：宿主 api 主版本 >= 插件要求主版本（规范：SemVer 区间，详见 01 §3.3）。 */
    public boolean compatibleWith(String hostApiVersion) {
        return major(hostApiVersion) >= major(platformVersion);
    }

    private static int major(String v) {
        if (v == null) {
            return 0;
        }
        int dot = v.indexOf('.');
        String head = dot > 0 ? v.substring(0, dot) : v;
        try {
            return Integer.parseInt(head.trim());
        } catch (NumberFormatException e) {
            return 0;
        }
    }
}
