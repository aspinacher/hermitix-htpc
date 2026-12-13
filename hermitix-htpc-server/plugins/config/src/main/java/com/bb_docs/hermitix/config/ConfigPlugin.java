package com.bb_docs.hermitix.config;

import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.ConfigService;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * CP-2 config-plugin 入口（P0-05，doc 03 CP-2 / doc 05 P0-05）。
 *
 * <p>职责：启动时加载 application.yml（snakeyaml）+ 环境变量覆盖，产出
 * {@link YamlConfigService} 并以 {@link ConfigService} 注册进 {@link ServiceRegistry}；
 * stop 时反注册（start/stop 成对，防悬挂引用）。
 *
 * <p>配置文件定位（宿主 P0-03 可显式指定）：
 * <ol>
 *   <li>系统属性 {@code -Dhermitix.config=/path/to/application.yml}；</li>
 *   <li>环境变量 {@code HERMITIX_CONFIG}（容器 env 通道，容器化部署 D-4）；</li>
 *   <li>工作目录 {@code ./application.yml} → {@code ./config/application.yml}；</li>
 *   <li>都不存在：空基线 + WARN（纯 env 驱动场景不致命，Secret 仍可注入）；</li>
 * </ol>
 *
 * <p>必填项快速失败（FP-C21）：系统属性 {@code hermitix.config.required} 或环境变量
 * {@code HERMITIX_CONFIG_REQUIRED}（逗号分隔完整扁平键）声明的键，在 yml 与 env
 * 均缺失时 start 抛 IllegalStateException。
 *
 * <p>宿主接线说明：server-api PluginContext 尚无 registerService 入口（已知待办）。
 * 宿主加载本插件后经 {@link #registry()} 取回服务表并纳入全局查找：
 * {@code ((ConfigPlugin) plugin).registry().require(ConfigService.class)}；
 * 待 api 增加 PluginContext.registerService 后，把该行替换为注册调用即可（行为不变）。
 */
public final class ConfigPlugin implements Plugin {

    private static final Logger log = LoggerFactory.getLogger(ConfigPlugin.class);

    static final String DEFAULT_CONFIG_RESOURCE = "application.yml";

    private final ServiceRegistry registry = new ServiceRegistry();

    private volatile YamlConfigService config;

    /** start 时缓存宿主持有上下文，供 stop() 反注册（api stop() 无参，见 06 §6 勘误）。 */
    private volatile PluginContext hostCtx;

    @Override
    public void start(PluginContext ctx) {
        this.hostCtx = ctx;
        String pluginId = ctx.pluginId();
        Path file = locate();
        List<String> required = requiredKeys();
        config = YamlConfigService.load(file, null, required);
        // start/stop 成对注册：插件自有表 + 宿主持有表（ctx.registerService，P0-05 接线）
        registry.put(ConfigService.class, config);
        registry.put(ServiceRegistry.class, registry);
        ctx.registerService(ConfigService.class, config);
        // 第230轮：管理端配置 API（admin-only，密钥只写不读，变更进审计）。Router 在 start 时可用。
        Router router = ctx.router();
        if (router != null) {
            ConfigEndpoints.register(router, ctx, config);
        }
        log.info("config-plugin started (pluginId={}, file={}, keys={}, required={})",
                pluginId, file, config.snapshot().size(), required);
    }

    @Override
    public void stop() {
        if (hostCtx != null) {
            hostCtx.unregisterService(ConfigService.class);
        }
        registry.remove(ConfigService.class);
        registry.clear();
        config = null;
        log.info("config-plugin stopped, services unregistered");
    }

    /** 宿主 P0-03 接入入口：取回本插件注册的服务表。 */
    public ServiceRegistry registry() {
        return registry;
    }

    /** 便捷访问：当前 ConfigService 实现。 */
    public ConfigService configService() {
        return config;
    }

    /** 配置文件定位顺序见类注释；返回最终采用路径（可能不存在，由 load 处理为空基线）。 */
    static Path locate() {
        String prop = System.getProperty("hermitix.config");
        if (prop != null && !prop.isBlank()) {
            return Path.of(prop.trim());
        }
        String envPath = System.getenv("HERMITIX_CONFIG");
        if (envPath != null && !envPath.isBlank()) {
            return Path.of(envPath.trim());
        }
        Path cwd = Path.of("").toAbsolutePath();
        Path direct = cwd.resolve(DEFAULT_CONFIG_RESOURCE);
        if (Files.isRegularFile(direct)) {
            return direct;
        }
        return cwd.resolve("config").resolve(DEFAULT_CONFIG_RESOURCE);
    }

    /** 必填键清单：hermitix.config.required / HERMITIX_CONFIG_REQUIRED（逗号分隔）。 */
    static List<String> requiredKeys() {
        String raw = System.getProperty("hermitix.config.required", System.getenv("HERMITIX_CONFIG_REQUIRED"));
        List<String> keys = new ArrayList<>();
        if (raw != null) {
            for (String token : raw.split(",")) {
                String t = token.trim();
                if (!t.isEmpty()) {
                    keys.add(t);
                }
            }
        }
        return List.copyOf(keys);
    }
}
