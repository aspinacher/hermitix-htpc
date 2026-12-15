package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.DocsMappers;
import com.bb_docs.hermitix.docs.service.DocsConfig;
import com.bb_docs.hermitix.docs.service.DocsHealthCheck;
import com.bb_docs.hermitix.docs.service.DocsStorage;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;

/**
 * M5 docs-plugin 入口（docs/05 主功能扩展方案，五域最后一域）。
 * 启动序列：配置 → 共享数据层 → mapper 全量断言 → Flyway V1（独立 history 表）→
 * 存储（不可用降级不阻断）→ 路由装配（受保护挂 DocsGuard）→ 健康登记。
 */
public final class DocsPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(DocsPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_docs_plugin";

    private DocsStorage storage;
    private java.util.concurrent.ScheduledExecutorService purgeScheduler;

    @Override
    public void start(PluginContext ctx) {
        DocsConfig cfg = DocsConfig.load(ctx.config(), ctx.pluginId());
        DataAccess data = ctx.service(DataAccess.class);

        data.registerMappers(DocsMappers.all());
        data.assertMappersRegistered(DocsMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        DocsStorage created;
        try {
            created = new DocsStorage(cfg);
        } catch (RuntimeException failure) {
            LOG.warn("docs-plugin: 对象存储不可用，以降级模式继续（{}）", String.valueOf(failure.getMessage()));
            created = DocsStorage.degraded(cfg);
        }
        this.storage = created;

        AuthService auth = ctx.service(AuthService.class);
        // EN-1：MySQL 方言创建 ngram 全文索引（H2 等非 MySQL 跳过，检索走 LIKE 兜底）
        boolean mysqlFulltext = ensureFulltextIndex(data);

        com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles = null;
        try {
            storageProfiles = ctx.service(com.bb_docs.hermitix.server.api.spi.StorageProfiles.class);
        } catch (IllegalStateException notYet) {
            // storage-plugin 可能后加载：拿不到不阻断启动（依赖声明已保证顺序，双保险）
        }
        DocsEndpoints.Ctx mctx = new DocsEndpoints.Ctx(data, cfg, storage, auth, mysqlFulltext, storageProfiles, ctx.events());
        DocsEndpoints.register(ctx.router(), mctx);

        ctx.registerHealth(new DocsHealthCheck(data, cfg, storage));
        startTrashPurge(cfg, data, storage);
        LOG.info("docs-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    /** OFF-25：回收站到期自动清理——启动 5 分钟后首跑，随后按配置间隔（默认 24h）固定延迟循环；
     *  异常只记日志不杀线程（形态对齐 vision VisionPlugin.startTrashPurge）。 */
    private void startTrashPurge(DocsConfig cfg, DataAccess data, DocsStorage storage) {
        int intervalHours = cfg.trashPurgeIntervalHours();
        if (intervalHours <= 0) {
            LOG.info("docs trash purge scheduled task disabled (trash.purge-interval-hours={})", intervalHours);
            return;
        }
        com.bb_docs.hermitix.docs.service.DocsTrashService trash =
                com.bb_docs.hermitix.docs.service.DocsTrashService.of(data, storage, cfg);
        this.purgeScheduler = java.util.concurrent.Executors.newSingleThreadScheduledExecutor(r -> {
            Thread t = new Thread(r, "docs-trash-purge");
            t.setDaemon(true);
            return t;
        });
        this.purgeScheduler.scheduleWithFixedDelay(() -> {
            try {
                java.util.Map<String, Object> result = trash.purgeExpired();
                Object purged = result.get("purgedCount");
                if (purged instanceof Integer count && count > 0) {
                    LOG.info("docs trash: 到期清理 {} 项", count);
                }
            } catch (RuntimeException failure) {
                LOG.warn("docs trash: 到期清理任务异常（{}）", String.valueOf(failure.getMessage()));
            }
        }, 300L, java.util.concurrent.TimeUnit.HOURS.toSeconds(intervalHours),
                java.util.concurrent.TimeUnit.SECONDS);
    }

    /** EN-1：MySQL 上创建 ngram FULLTEXT 索引（幂等，已存在/失败均不阻断启动）。 */
    private boolean ensureFulltextIndex(DataAccess data) {
        try (var conn = data.dataSource().getConnection()) {
            String product = conn.getMetaData().getDatabaseProductName();
            if (product == null || !product.toLowerCase(java.util.Locale.ROOT).contains("mysql")) {
                LOG.info("docs-plugin: 非 MySQL（{}），全文检索走 LIKE 兜底", product);
                return false;
            }
            try (var st = conn.createStatement()) {
                st.execute("ALTER TABLE docs_document ADD FULLTEXT INDEX ft_docs_title_content (title, content_text) WITH PARSER ngram");
                LOG.info("docs-plugin: ngram FULLTEXT 索引已创建");
            } catch (java.sql.SQLException exists) {
                LOG.info("docs-plugin: ngram FULLTEXT 索引已存在或创建跳过（{}）", String.valueOf(exists.getMessage()));
            }
            return true;
        } catch (Throwable failure) {
            LOG.warn("docs-plugin: 全文索引探测失败，走 LIKE 兜底（{}）", String.valueOf(failure.getMessage()));
            return false;
        }
    }

    @Override
    public void stop() {
        if (purgeScheduler != null) {
            purgeScheduler.shutdownNow();
            purgeScheduler = null;
        }
        if (storage != null) {
            storage.close();
            storage = null;
        }
        LOG.info("docs-plugin stopped, storage closed");
    }
}
