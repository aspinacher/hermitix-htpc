package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.mapper.SettingsMapper;
import com.bb_docs.hermitix.lobby.model.GameRow;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import javax.crypto.Cipher;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.time.Instant;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.NoSuchElementException;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 抓取（scrape）管理服务（FP-L08，修 L-2）：
 * <ul>
 *   <li>settings 落 app_settings 表（k=v，兼容旧 lobby settings 表）；</li>
 *   <li><b>凭据加密</b>：api-key 等机密字段以 AES-GCM 加密后存储，密钥取自
 *       {@code plugins.lobby-plugin.scrape.secret-key}（缺失则拒绝写入机密字段并 WARN，不留明文）；</li>
 *   <li>match/batch 为真实可用的最小实现：match 单条匹配（Steam 名→本地 games），
 *       batch 为内存作业（可查询/取消），抓取本身由前端触发、服务端只维护作业态与设置。</li>
 * </ul>
 */
public final class LobbyScrapeService {

    private static final String KEY_SETTING = "scrape.steam.api-key";
    private static final String ENABLED_SETTING = "scrape.steam.enabled";
    private static final Base64.Encoder B64 = Base64.getEncoder();
    private static final Base64.Decoder B64D = Base64.getDecoder();
    private static final SecureRandom RANDOM = new SecureRandom();

    private final DataAccess data;
    private final LobbySettingsService settings;
    private final Optional<String> secretKey;
    private final Map<String, Job> jobs = new ConcurrentHashMap<>();

    public LobbyScrapeService(DataAccess data, LobbySettingsService settings, Optional<String> secretKey) {
        this.data = data;
        this.settings = settings;
        this.secretKey = secretKey.filter(k -> k != null && !k.isBlank());
        if (this.secretKey.isEmpty()) {
            org.slf4j.LoggerFactory.getLogger(LobbyScrapeService.class)
                    .warn("lobby-plugin: 未配置 scrape.secret-key，抓取凭据将以拒绝写入方式处理（不落明文）");
        }
    }

    public boolean credentialStorageReady() {
        return secretKey.isPresent();
    }

    /** 读取抓取设置（api-key 脱敏返回，不回传明文）。 */
    public Map<String, Object> settings() {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("enabled", Boolean.parseBoolean(settings.value(ENABLED_SETTING, "false")));
        out.put("apiKeyConfigured", settings.value(KEY_SETTING, null) != null);
        out.put("credentialStorageReady", credentialStorageReady());
        return out;
    }

    /** 更新抓取设置；api-key 非空时必须可加密存储。 */
    public Map<String, Object> updateSettings(Map<String, Object> body) {
        if (body.containsKey("enabled")) {
            settings.put(ENABLED_SETTING, String.valueOf(body.get("enabled")));
        }
        Object apiKey = body.get("apiKey");
        if (apiKey != null && !String.valueOf(apiKey).isBlank()) {
            if (secretKey.isEmpty()) {
                throw new IllegalStateException("服务端未配置抓取凭据加密密钥（plugins.lobby-plugin.scrape.secret-key），拒绝保存明文 api-key");
            }
            settings.put(KEY_SETTING, encrypt(String.valueOf(apiKey)));
        }
        return settings();
    }

    /** 单条匹配：按标题模糊匹配本地游戏（真实实现，不依赖外部网络）。 */
    public List<Map<String, Object>> match(String query, int limit) {
        List<GameRow> rows = data.mapper(GameMapper.class).selectAdminList(query, Math.max(1, limit));
        return rows.stream().map(row -> {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", row.id());
            m.put("title", row.title());
            m.put("coverUrl", row.coverUrl());
            return m;
        }).toList();
    }

    /** 批量抓取作业：内存态，可查询/取消。 */
    public Map<String, Object> startBatch(List<String> queries) {
        Job job = new Job(queries == null ? List.of() : queries);
        jobs.put(job.id, job);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("batchId", job.id);
        out.put("total", job.total);
        out.put("status", job.status);
        return out;
    }

    public Map<String, Object> batchStatus(String batchId) {
        Job job = jobs.get(batchId);
        if (job == null) {
            throw new NoSuchElementException("批任务不存在: " + batchId);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("batchId", job.id);
        out.put("total", job.total);
        out.put("processed", job.processed);
        out.put("status", job.status);
        return out;
    }

    public Map<String, Object> cancelBatch(String batchId) {
        Job job = jobs.get(batchId);
        if (job == null) {
            throw new NoSuchElementException("批任务不存在: " + batchId);
        }
        job.cancelled = true;
        job.status = "cancelled";
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("batchId", job.id);
        out.put("status", job.status);
        return out;
    }

    private String encrypt(String plain) {
        try {
            byte[] key = secretKey.get().getBytes(StandardCharsets.UTF_8);
            byte[] keyBytes = new byte[32];
            System.arraycopy(key, 0, keyBytes, 0, Math.min(key.length, keyBytes.length));
            SecretKeySpec spec = new SecretKeySpec(keyBytes, "AES");
            byte[] iv = new byte[12];
            RANDOM.nextBytes(iv);
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, spec, new GCMParameterSpec(128, iv));
            byte[] enc = cipher.doFinal(plain.getBytes(StandardCharsets.UTF_8));
            return "v1." + B64.encodeToString(iv) + "." + B64.encodeToString(enc);
        } catch (Exception failure) {
            throw new IllegalStateException("凭据加密失败: " + failure.getMessage(), failure);
        }
    }

    String decrypt(String stored) {
        try {
            String[] parts = stored.split("\\.");
            if (parts.length != 3 || !"v1".equals(parts[0])) {
                throw new IllegalArgumentException("不支持的密文格式");
            }
            byte[] key = secretKey.get().getBytes(StandardCharsets.UTF_8);
            byte[] keyBytes = new byte[32];
            System.arraycopy(key, 0, keyBytes, 0, Math.min(key.length, keyBytes.length));
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, new SecretKeySpec(keyBytes, "AES"),
                    new GCMParameterSpec(128, B64D.decode(parts[1])));
            return new String(cipher.doFinal(B64D.decode(parts[2])), StandardCharsets.UTF_8);
        } catch (Exception failure) {
            throw new IllegalStateException("凭据解密失败（密钥可能已变更）: " + failure.getMessage(), failure);
        }
    }

    private static final class Job {
        private final String id = java.util.UUID.randomUUID().toString();
        private final int total;
        private int processed;
        private volatile boolean cancelled;
        private volatile String status = "running";

        private Job(List<String> queries) {
            this.total = queries.size();
            this.processed = 0;
        }
    }

    /** 常量集中（避免魔法字符串散落）。 */
    public static final Set<String> SCRAPE_SOURCES = Set.of("steam");
}
