package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.MusicMappers;
import com.bb_docs.hermitix.music.service.MusicConfig;
import com.bb_docs.hermitix.music.service.MusicAudioDuration;
import com.bb_docs.hermitix.music.service.MusicEnrichService;
import com.bb_docs.hermitix.music.service.MusicHealthCheck;
import com.bb_docs.hermitix.music.service.MusicScanService;
import com.bb_docs.hermitix.music.service.MusicStorage;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;

/**
 * M1 music-plugin 入口（docs/05 主功能扩展方案）。
 * 启动序列：配置 → 共享数据层 → mapper 全量断言 → Flyway V1（独立 history 表）→
 * 存储（不可用降级不阻断）→ 路由装配（受保护挂 MusicGuard）→ 健康登记。
 */
public final class MusicPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(MusicPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_music_plugin";

    private MusicStorage storage;
    private MusicEndpoints endpoints;

    @Override
    public void start(PluginContext ctx) {
        MusicConfig cfg = MusicConfig.load(ctx.config(), ctx.pluginId());
        // 第279轮·BE-02：时长补全 ffprobe 路径装配（配置项 + PATH 查找，与 media 同口径）。
        MusicAudioDuration.configureFfprobePath(cfg.ffprobePath());
        DataAccess data = ctx.service(DataAccess.class);

        data.registerMappers(MusicMappers.all());
        data.assertMappersRegistered(MusicMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        MusicStorage created;
        try {
            created = new MusicStorage(cfg);
        } catch (RuntimeException failure) {
            LOG.warn("music-plugin: 对象存储不可用，以降级模式继续（{}）", String.valueOf(failure.getMessage()));
            created = MusicStorage.degraded(cfg);
        }
        this.storage = created;

        MusicScanService scan = new MusicScanService(cfg, data, storage);
        AuthService auth = ctx.service(AuthService.class);
        this.endpoints = new MusicEndpoints();
        com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles = null;
        try {
            storageProfiles = ctx.service(com.bb_docs.hermitix.server.api.spi.StorageProfiles.class);
        } catch (IllegalStateException notYet) {
            // storage-plugin 可能后加载：拿不到不阻断启动（依赖声明已保证顺序，双保险）
        }
        MusicEndpoints.Ctx mctx = new MusicEndpoints.Ctx(data, cfg, storage, scan, auth, storageProfiles);
        // MUS-15 歌词同步（第264轮）：必须先于 MusicEndpoints 注册——宿主路由 first-match-wins（RouterImpl.invokeRoute），
        // /api/music/tracks/{id}/lyrics 静态段族不得被后注册动态段吞掉（media MediaPlayerFeatures 同纪律，
        // 回归守护见 MusicLyricsRouteOrderTest）。
        MusicLyricsEndpoints.register(ctx.router(), mctx);
        // MUS-04 评分 + MUS-02 完整率（P1/P2 小项批）：同一注册顺序纪律——/api/music/tracks/{id}/rating
        // 静态段族与 /api/music/metadata/* 先于 MusicEndpoints 注册（回归守护见 MusicRatingEndpointsTest）。
        MusicRatingEndpoints.register(ctx.router(), mctx);
        // MUS-04 曲目标签（T-MUS-05 planned POST/DELETE /tracks/{id}/tags）：同一注册顺序纪律——
        // /api/music/tracks/{id}/tags 静态段族先于 MusicEndpoints 注册（回归守护见 MusicTagEndpointsTest）。
        MusicTagEndpoints.register(ctx.router(), mctx);
        MusicMetadataEndpoints.register(ctx.router(), mctx,
                new MusicEnrichService(data, storage::read));
        // COM-11 续播卡 music 域数据面（对齐 media /api/playback 形态）：同一注册顺序纪律——
        // /api/music/playback/* 静态段族先于 MusicEndpoints 注册（回归守护见 MusicPlaybackEndpointsTest）。
        MusicPlaybackEndpoints.register(ctx.router(), mctx);
        MusicEndpoints.register(ctx.router(), mctx);

        ctx.registerHealth(new MusicHealthCheck(data, cfg, storage));
        LOG.info("music-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    @Override
    public void stop() {
        if (storage != null) {
            storage.close();
            storage = null;
        }
        endpoints = null;
        LOG.info("music-plugin stopped, storage closed");
    }
}
