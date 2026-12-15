package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.service.AuthFlow;
import com.bb_docs.hermitix.media.service.MediaHealthCheck;
import com.bb_docs.hermitix.media.service.MediaPluginConfig;
import com.bb_docs.hermitix.media.service.MediaScanService;
import com.bb_docs.hermitix.media.service.MediaTranscodeService;
import com.bb_docs.hermitix.media.service.PosterService;
import com.bb_docs.hermitix.media.service.MetadataService;
import com.bb_docs.hermitix.media.service.PlaybackService;
import com.bb_docs.hermitix.media.service.StorageService;
import com.bb_docs.hermitix.media.service.TranscodeProfileService;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;

/**
 * CP-3 media-plugin 入口（P1-09~12，docs/03 §CP-x / docs/04 §4）。
 * <p>启动序列：配置 → 数据源 → mapper 全量断言（M-2）→ Flyway 迁移 → 存储（M-6 校验）→
 * 转码 profile 确保内置 8 个（M-5 唯一来源=DB）→ 路由装配（受保护挂 AuthFlow.guard）→ 健康登记。
 */
public final class MediaPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(MediaPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_media_plugin";

    private DataAccess data;
    private StorageService storage;
    private MediaTranscodeService transcode;
    private MediaEndpoints endpoints;

    @Override
    public void start(PluginContext ctx) {
        MediaPluginConfig cfg = MediaPluginConfig.load(ctx.config(), ctx.pluginId());
        this.data = ctx.service(DataAccess.class);

        // M-2：全部 mapper 启动期注册并断言（杜绝旧 media 漏注册 → 运行期 BindingException）
        data.registerMappers(MediaMappers.all());
        data.assertMappersRegistered(MediaMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        // M-6：public-endpoint 校验（缺失 WARN，预签名回落到内网端点）
        if (!cfg.s3PublicEndpointConfigured()) {
            LOG.warn("media-plugin: s3.public-endpoint 未配置，预签名直链将使用内网端点 {}（容器外客户端可能不可达）", cfg.s3Endpoint());
        }

        StorageService created;
        try {
            created = new StorageService(cfg);
        } catch (RuntimeException failure) {
            LOG.warn("media-plugin: 对象存储不可用，以降级模式继续（{}）", String.valueOf(failure.getMessage()));
            created = new StorageService(cfg, true);
        }
        this.storage = created;

        // M-5：内置 profile 唯一来源=DB（V4 种子；构造时幂等补齐，删重复默认集）
        TranscodeProfileService profiles = new TranscodeProfileService(data);

        MediaScanService scan = new MediaScanService(cfg, data, storage);
        PlaybackService playback = new PlaybackService(data);
        MetadataService metadata = new MetadataService(cfg);
        this.transcode = new MediaTranscodeService(data, cfg, storage, profiles);

        AuthService auth = ctx.service(AuthService.class);
        this.endpoints = new MediaEndpoints();
        PosterService poster = new PosterService(data, cfg, storage);
        com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles = null;
        try {
            storageProfiles = ctx.service(com.bb_docs.hermitix.server.api.spi.StorageProfiles.class);
        } catch (IllegalStateException notYet) {
            // storage-plugin 可能后加载：拿不到不阻断启动，请求期校验自然降级
        }
        MediaEndpoints.Ctx mctx = new MediaEndpoints.Ctx(data, cfg, storage, profiles, scan, playback, metadata, transcode, auth, poster, storageProfiles, ctx.events());
        // 播放器侧功能点（MED-05 收藏 / MED-13 字幕 / MED-14 音轨 / MED-25 跳片头片尾）：
        // 必须先于 MediaEndpoints.register —— /api/media/favorites 静态段若晚于 /api/media/{id} 注册会被吞掉
        //（宿主路由 first-match-wins，RouterImpl.invokeRoute；同机制先例 /api/transcode/profiles 先于 {taskId}）。
        MediaPlayerFeatures.register(ctx.router(), mctx);
        MediaEndpoints.register(ctx.router(), mctx);
        // SE-9：自动转码定时任务（transcode.auto-enabled 控制，默认开）
        this.transcode.startAutoScan();

        ctx.registerHealth(new MediaHealthCheck(data, cfg));
        LOG.info("media-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    @Override
    public void stop() {
        if (transcode != null) {
            transcode.close();
        }
        if (storage != null) {
            storage.close();
        }
        if (endpoints != null) {
            endpoints = null;
        }
        LOG.info("media-plugin stopped, transcode/storage closed");
    }
}
