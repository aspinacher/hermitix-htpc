package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMappers;
import com.bb_docs.hermitix.book.service.BookConfig;
import com.bb_docs.hermitix.book.service.BookHealthCheck;
import com.bb_docs.hermitix.book.service.BookStorage;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;

/**
 * M3 book-plugin 入口（docs/05 主功能扩展方案）。
 * 启动序列：配置 → 共享数据层 → mapper 全量断言 → Flyway V1（独立 history 表）→
 * 存储（不可用降级不阻断）→ 路由装配（受保护挂 BookGuard）→ 健康登记。
 */
public final class BookPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(BookPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_book_plugin";

    private BookStorage storage;

    @Override
    public void start(PluginContext ctx) {
        BookConfig cfg = BookConfig.load(ctx.config(), ctx.pluginId());
        DataAccess data = ctx.service(DataAccess.class);

        data.registerMappers(BookMappers.all());
        data.assertMappersRegistered(BookMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        BookStorage created;
        try {
            created = new BookStorage(cfg);
        } catch (RuntimeException failure) {
            LOG.warn("book-plugin: 对象存储不可用，以降级模式继续（{}）", String.valueOf(failure.getMessage()));
            created = BookStorage.degraded(cfg);
        }
        this.storage = created;

        AuthService auth = ctx.service(AuthService.class);
        com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles = null;
        try {
            storageProfiles = ctx.service(com.bb_docs.hermitix.server.api.spi.StorageProfiles.class);
        } catch (IllegalStateException notYet) {
            // storage-plugin 可能后加载：拿不到不阻断启动（依赖声明已保证顺序，双保险）
        }
        BookEndpoints.Ctx mctx = new BookEndpoints.Ctx(data, cfg, storage, auth, storageProfiles);
        // BOO-24 统计与想读：/api/books/wants|stats 为 3 段静态，与在役 /api/books/{id} 同段数——
        // 宿主 first-match-wins（RouterImpl.invokeRoute 注册序扫描）下必须先于 BookEndpoints 注册
        // （机制先例 /api/transcode/profiles 先于 {taskId}；回归防护见 BookShelfRouteOrderTest）。
        BookReadingStatusEndpoints.register(ctx.router(), mctx);
        BookEndpoints.register(ctx.router(), mctx);
        // BOO-04 书签/笔记（T-BOO-04 服务端实现）：嵌套路由形态（/api/books/{id}/bookmarks|notes）
        // 与 /api/books/{id} 段数不同，first-match-wins 下互不遮蔽；回归防护见 BookMarksRouteOrderTest。
        BookMarksEndpoints.register(ctx.router(), mctx);
        // BOO-11 CBZ 页面清单 + BOO-02 元数据（嵌套路由形态，段数与 {id} 不同，无遮蔽风险）
        BookFormatEndpoints.register(ctx.router(), mctx);
        BookMetadataEndpoints.register(ctx.router(), mctx);
        // BOO-21 有声书章节清单（嵌套路由形态，尾段字面量 "chapters" 唯一，无遮蔽风险；回归防护见 BookAudioRouteOrderTest）
        BookAudioEndpoints.register(ctx.router(), mctx);

        ctx.registerHealth(new BookHealthCheck(data, cfg, storage));
        LOG.info("book-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    @Override
    public void stop() {
        if (storage != null) {
            storage.close();
            storage = null;
        }
        LOG.info("book-plugin stopped, storage closed");
    }
}
