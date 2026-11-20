package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.lobby.mapper.EmulatorTemplateMapper;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.service.LobbyCatalogService;
import com.bb_docs.hermitix.lobby.service.LobbyPackageService;
import com.bb_docs.hermitix.lobby.service.LobbyScrapeService;
import com.bb_docs.hermitix.lobby.service.LobbySettingsService;
import com.bb_docs.hermitix.lobby.service.SteamProxyService;
import com.bb_docs.hermitix.lobby.service.LobbySyncService;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;
import java.util.Optional;

/**
 * CP-4 lobby-plugin 入口（P1-05~08，docs/03 §CP-x / docs/04 §4）。
 * <p>启动序列：配置 → 数据源 → mapper 全量断言 → Flyway 迁移（独立 history）→ 服务装配 →
 * 路由装配（受保护挂 auth.guard()，管理端加权限校验）→ 健康登记。
 */
public final class LobbyPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(LobbyPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_lobby_plugin";

    private DataAccess data;

    @Override
    public void start(PluginContext ctx) {
        this.data = ctx.service(DataAccess.class);

        // mapper 全量注册并断言（media M-2 教训前置）
        data.registerMappers(LobbyMappers.all());
        data.assertMappersRegistered(LobbyMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        LobbySyncService sync = new LobbySyncService(data);
        LobbySettingsService settings = new LobbySettingsService(data);
        LobbyPackageService packages = new LobbyPackageService(data);
        LobbyCatalogService catalog = new LobbyCatalogService(data);
        EmulatorTemplateMapper templates = data.mapper(EmulatorTemplateMapper.class);

        // 取 AuthService 用 ctx.service(...)（宿主 ctx.auth() 当前恒返回 null——HostApplication 传入的 auth 为空）
        AuthService auth = ctx.service(AuthService.class);
        // 抓取凭据加密密钥（plugins.lobby-plugin.scrape.secret-key；缺失则拒绝保存明文凭据）
        Optional<String> scrapeKey = ctx.config().get(ctx.pluginId(), "scrape.secret-key");
        LobbyScrapeService scrape = new LobbyScrapeService(data, settings, scrapeKey);
        SteamProxyService steam = new SteamProxyService();
        LobbyEndpoints.Ctx ectx = new LobbyEndpoints.Ctx(sync, settings, packages, catalog, templates,
                auth, ctx.descriptor().version(), scrape, steam);
        LobbyEndpoints.register(ctx.router(), ectx);

        ctx.registerHealth(new LobbyHealthCheck(data));
        LOG.info("lobby-plugin started (id={}, version={})", ctx.pluginId(), ctx.descriptor().version());
    }

    @Override
    public void stop() {
        LOG.info("lobby-plugin stopped");
    }

    /** lobby 健康探针：数据源可用 + mapper 注册数。 */
    static final class LobbyHealthCheck implements HealthCheck {

        private final DataAccess data;

        LobbyHealthCheck(DataAccess data) {
            this.data = data;
        }

        @Override
        public String name() {
            return "lobby";
        }

        @Override
        public HealthResult check() {
            try {
                // countAll 返回 long（与 XML resultType 对齐），primitive 无需判空
                long templates = data.mapper(EmulatorTemplateMapper.class).countAll();
                return HealthResult.up("lobby ok, templates=" + templates);
            } catch (Throwable failure) {
                // 捕获 Throwable：代理层 InvocationTargetException 包裹的真实异常在 getCause()，
                // 且 getMessage() 可能为 null——必须带类名+cause，否则探针只报 "unavailable: null" 无法定位
                Throwable root = failure.getCause() != null ? failure.getCause() : failure;
                return HealthResult.down("lobby unavailable: " + root.getClass().getName() + ": " + root.getMessage());
            }
        }
    }
}
