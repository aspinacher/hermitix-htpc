package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper;
import com.bb_docs.hermitix.lobby.model.GameFullRow;
import com.bb_docs.hermitix.lobby.model.JournalEntry;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Locale;

/**
 * ROM 托管服务（契约六节 B10/B11/B12）。
 * <p>上传照 book 模式：raw body 直传、服务端算 sha256 与客户端比对（不一致 409）；
 * 对象键 &lt;rom.prefix&gt;games/&lt;gameId&gt;/&lt;原文件名&gt;；games 行同步 rom_* 四字段。
 * <p>属主纪律：上传仅条目属主；下载/校验=可见即可（全局或本人）；删除=属主/admin。
 * <p>games 的 rom 字段写补 sync_journal（C8 同源，entity=game）。
 */
public final class LobbyRomService {

    private static final Logger LOG = LoggerFactory.getLogger(LobbyRomService.class);
    private static final ObjectMapper JSON = new ObjectMapper();

    private final DataAccess data;
    private final LobbyRomConfig cfg;
    private final RomStorage storage;

    public LobbyRomService(DataAccess data, LobbyRomConfig cfg, RomStorage storage) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
    }

    /**
     * 上传 ROM（仅属主）：raw body 直传；客户端 sha256/size 提供则比对，不一致 409。
     * 返回 {objectKey, sha256, size, format}。
     */
    public Map<String, Object> upload(long userId, String gameId, byte[] body,
            String clientSha256, Long clientSize, String fileName) {
        if (body == null || body.length == 0) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空（需 octet-stream ROM 文件）");
        }
        if (body.length > cfg.uploadMaxBytes()) {
            throw new ApiException(ErrorCode.PAYLOAD_TOO_LARGE, "ROM 超过上传上限（" + cfg.uploadMaxBytes() + " 字节）");
        }
        GameFullRow existing = requireVisible(userId, gameId);
        if (existing.userId() == null || existing.userId() != userId) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅条目属主可上传 ROM");
        }
        if (storage.isDegraded()) {
            throw new ApiException(ErrorCode.INTERNAL, "ROM 对象存储不可用（degraded 模式）");
        }
        String sha256 = sha256Hex(body);
        if (clientSha256 != null && !clientSha256.isBlank() && !clientSha256.trim().equalsIgnoreCase(sha256)) {
            throw new ApiException(ErrorCode.CONFLICT,
                    "sha256 校验不一致：客户端=" + clientSha256.trim() + " 服务端=" + sha256);
        }
        if (clientSize != null && clientSize != body.length) {
            throw new ApiException(ErrorCode.CONFLICT,
                    "size 校验不一致：客户端=" + clientSize + " 服务端=" + body.length);
        }
        String name = sanitizeFileName(fileName);
        String format = extensionOf(name);
        String key = cfg.romPrefix() + "games/" + gameId + "/" + name;
        storage.put(key, body, "application/octet-stream");
        GameFullRow updated = new GameFullRow(existing.id(), existing.userId(), existing.title(), existing.normalizedTitle(),
                existing.summary(), existing.releaseDate(), existing.coverUrl(), existing.rating(),
                existing.version() + 1, false, java.time.Instant.now(),
                existing.systemName(), existing.source(), existing.steamAppid(),
                key, sha256, (long) body.length, format);
        data.mapper(GameMapper.class).updateRom(gameId, userId, false, key, sha256, (long) body.length, format);
        journal(userId, existing, key, sha256, (long) body.length, format);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("objectKey", key);
        out.put("sha256", sha256);
        out.put("size", (long) body.length);
        out.put("format", format);
        return out;
    }

    /**
     * B11 下载信息：{url(presign, public endpoint), sha256, size, format, expiresIn}；无 ROM → 404。
     */
    public Map<String, Object> romInfo(long userId, String gameId) {
        GameFullRow existing = requireVisible(userId, gameId);
        if (existing.romObjectKey() == null || existing.romObjectKey().isBlank()) {
            throw new ApiException(ErrorCode.NOT_FOUND, "该游戏没有 ROM: " + gameId);
        }
        if (storage.isDegraded()) {
            throw new ApiException(ErrorCode.INTERNAL, "ROM 对象存储不可用（degraded 模式）");
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("url", storage.presignGetUrl(existing.romObjectKey(), cfg.s3PresignTtl()));
        out.put("sha256", existing.romSha256());
        out.put("size", existing.romSize());
        out.put("format", existing.romFormat());
        out.put("expiresIn", cfg.s3PresignTtl());
        return out;
    }

    /** B12 进房前校验：{objectKey, sha256, size, exists}。 */
    public Map<String, Object> romVerify(long userId, String gameId) {
        GameFullRow existing = requireVisible(userId, gameId);
        boolean hasRom = existing.romObjectKey() != null && !existing.romObjectKey().isBlank();
        boolean exists = false;
        if (hasRom && !storage.isDegraded()) {
            exists = storage.exists(existing.romObjectKey());
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("objectKey", existing.romObjectKey());
        out.put("sha256", existing.romSha256());
        out.put("size", existing.romSize());
        out.put("exists", exists);
        return out;
    }

    /** 删除 ROM：属主/admin；删对象（尽力）+ 清 games 字段 + journal。 */
    public Map<String, Object> deleteRom(long userId, boolean admin, String gameId) {
        GameFullRow existing = requireVisible(userId, gameId);
        boolean global = existing.userId() == null;
        if (!global && existing.userId() != userId) {
            throw new ApiException(ErrorCode.NOT_FOUND, "游戏不存在: " + gameId);
        }
        if (global && !admin) {
            throw new ApiException(ErrorCode.FORBIDDEN, "全局条目 ROM 仅管理员可删");
        }
        String oldKey = existing.romObjectKey();
        if (oldKey != null && !oldKey.isBlank() && !storage.isDegraded()) {
            try {
                storage.delete(oldKey);
            } catch (RuntimeException failure) {
                LOG.warn("ROM 对象删除失败（字段仍清除）key={}: {}", oldKey, String.valueOf(failure.getMessage()));
            }
        }
        data.mapper(GameMapper.class).updateRom(gameId, global ? null : userId, global,
                null, null, null, null);
        journal(userId, existing, null, null, null, null);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "deleted");
        out.put("gameId", gameId);
        out.put("objectKey", oldKey);
        return out;
    }

    // ---------------------------------------------------------------- 内部工具

    private GameFullRow requireVisible(long userId, String id) {
        GameFullRow row = data.mapper(GameMapper.class).selectFullById(id);
        if (row == null || row.deleted()) {
            throw new ApiException(ErrorCode.NOT_FOUND, "游戏不存在: " + id);
        }
        if (row.userId() != null && row.userId() != userId) {
            throw new ApiException(ErrorCode.NOT_FOUND, "游戏不存在: " + id);
        }
        return row;
    }

    /** rom 字段写 journal（C8 同源：entity=game，payload 全量含 rom 字段）。 */
    private void journal(long userId, GameFullRow before, String key, String sha256, Long size, String format) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("title", before.title());
        payload.put("normalized_title", before.normalizedTitle());
        payload.put("summary", before.summary());
        payload.put("release_date", before.releaseDate());
        payload.put("cover_url", before.coverUrl());
        payload.put("rating", before.rating());
        payload.put("system_name", before.systemName());
        payload.put("source", before.source());
        payload.put("steam_appid", before.steamAppid());
        payload.put("rom_object_key", key);
        payload.put("rom_sha256", sha256);
        payload.put("rom_size", size);
        payload.put("rom_format", format);
        String json;
        try {
            json = JSON.writeValueAsString(payload);
        } catch (Exception failure) {
            json = "{}";
        }
        data.mapper(SyncJournalMapper.class).append(
                JournalEntry.of(userId, "game", before.id(), "upsert", before.version() + 1, json));
    }

    /** 文件名消毒：取 basename、去 ..、仅保留 [A-Za-z0-9._-]；空则 rom.bin；上限 200。 */
    static String sanitizeFileName(String raw) {
        String name = raw == null ? "" : raw.trim();
        int slash = Math.max(name.lastIndexOf('/'), name.lastIndexOf('\\'));
        if (slash >= 0) {
            name = name.substring(slash + 1);
        }
        StringBuilder cleaned = new StringBuilder();
        for (char ch : name.toCharArray()) {
            if (Character.isLetterOrDigit(ch) || ch == '.' || ch == '_' || ch == '-') {
                cleaned.append(ch);
            }
        }
        String result = cleaned.toString().replace("..", ".");
        if (result.isBlank() || result.chars().allMatch(ch -> ch == '.')) {
            result = "rom.bin";
        }
        if (result.length() > 200) {
            result = result.substring(result.length() - 200);
        }
        return result;
    }

    static String extensionOf(String fileName) {
        int dot = fileName.lastIndexOf('.');
        if (dot < 0 || dot == fileName.length() - 1) {
            return null;
        }
        String ext = fileName.substring(dot + 1).toLowerCase(Locale.ROOT);
        return ext.length() > 16 ? ext.substring(0, 16) : ext;
    }

    public static String sha256Hex(byte[] content) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            byte[] hash = digest.digest(content);
            StringBuilder out = new StringBuilder(hash.length * 2);
            for (byte b : hash) {
                out.append(Character.forDigit((b >> 4) & 0xF, 16));
                out.append(Character.forDigit(b & 0xF, 16));
            }
            return out.toString();
        } catch (NoSuchAlgorithmException impossible) {
            throw new IllegalStateException("JVM 缺少 SHA-256", impossible);
        }
    }
}
