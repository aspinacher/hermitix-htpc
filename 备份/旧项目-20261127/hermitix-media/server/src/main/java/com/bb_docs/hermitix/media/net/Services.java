package com.bb_docs.hermitix.media.net;

import com.bb_docs.hermitix.media.config.AppConfig;
import com.bb_docs.hermitix.media.db.MyBatisFactory;
import com.bb_docs.hermitix.media.service.DiscoveryService;
import com.bb_docs.hermitix.media.service.MediaScanService;
import com.bb_docs.hermitix.media.service.MetadataService;
import com.bb_docs.hermitix.media.service.StorageService;
import com.bb_docs.hermitix.media.service.AuthService;
import com.bb_docs.hermitix.media.service.AuthService;
import com.bb_docs.hermitix.media.service.TokenService;
import com.bb_docs.hermitix.media.service.TranscodeProfileService;
import com.bb_docs.hermitix.media.service.TranscodeService;

import java.time.LocalDateTime;

/** 服务容器：集中持有全部依赖，避免在路由层散落构造 */
public final class Services implements AutoCloseable {

    public final AppConfig cfg;
    public final MyBatisFactory db;
    public final StorageService storage;
    public final TokenService tokens;
    public final MetadataService metadata;
    public final AuthService auth;
    public final TranscodeProfileService transcodeProfiles;
    public final TranscodeService transcode;
    public final MediaScanService scan;
    public final DiscoveryService discovery;

    public Services() {
        this.cfg = AppConfig.load();
        this.db = new MyBatisFactory(cfg);
        this.storage = new StorageService(cfg);
        this.tokens = new TokenService(cfg);
        this.metadata = new MetadataService(cfg);
        // profile 注册表先装配（TranscodeService 解析 profile 依赖它）
        this.transcodeProfiles = new TranscodeProfileService(db);
        this.auth = new AuthService(db);
        this.transcode = new TranscodeService(cfg, db, storage, transcodeProfiles);
        this.scan = new MediaScanService(cfg, db, storage);
        this.discovery = new DiscoveryService(cfg);
    }

    public void startDiscovery() {
        discovery.start();
    }

    @Override
    public void close() {
        try { transcode.close(); } catch (Exception ignored) { }
        try { discovery.close(); } catch (Exception ignored) { }
        try { tokens.close(); } catch (Exception ignored) { }
        try { storage.close(); } catch (Exception ignored) { }
        try { db.close(); } catch (Exception ignored) { }
    }
}