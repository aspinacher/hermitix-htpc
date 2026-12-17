package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.model.GameFullRow;
import com.bb_docs.hermitix.lobby.service.LobbyRomConfig;
import com.bb_docs.hermitix.lobby.service.LobbyRomService;
import com.bb_docs.hermitix.lobby.service.RomStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** ROM 托管服务回归（契约六节 B10/B11/B12；S3 用接口桩，H2 真实 games 行）。 */
class LobbyRomServiceTest {

    /** 内存桩：对象存 Map；presign 返回固定格式 URL。 */
    static final class StubRomStorage implements RomStorage {
        final Map<String, byte[]> objects = new HashMap<>();
        boolean degraded = false;
        int deleteCalls = 0;

        @Override public boolean isDegraded() { return degraded; }

        @Override public void put(String key, byte[] content, String contentType) { objects.put(key, content); }

        @Override public String presignGetUrl(String key, long ttlSeconds) {
            return "http://stub.local/" + key + "?ttl=" + ttlSeconds;
        }

        @Override public boolean exists(String key) { return objects.containsKey(key); }

        @Override public void delete(String key) { deleteCalls++; objects.remove(key); }

        @Override public void close() { }
    }

    private DataAccess data;
    private StubRomStorage storage;
    private LobbyRomService roms;

    @BeforeEach
    void setUp() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        data = DataAccess.start(DataPluginConfig.of("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1"));
        data.registerMappers(LobbyMappers.all());
        data.assertMappersRegistered(LobbyMappers.all());
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_lobby_rom_test");
        storage = new StubRomStorage();
        roms = new LobbyRomService(data, LobbyRomConfig.empty(), storage);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private String createOwnGame(long userId, String title) {
        String id = UUID.randomUUID().toString();
        data.mapper(GameMapper.class).insertFull(new GameFullRow(id, userId, title, title,
                null, null, null, null, 1L, false, Instant.now(), null, "manual", null, null, null, null, null));
        return id;
    }

    @Test
    void uploadComputesSha256AndUpdatesGameRow() {
        String gameId = createOwnGame(7L, "ROM 游戏");
        byte[] body = "hello-rom".getBytes(java.nio.charset.StandardCharsets.UTF_8);
        Map<String, Object> out = roms.upload(7L, gameId, body, null, null, "game.smc");
        assertEquals("roms/games/" + gameId + "/game.smc", out.get("objectKey"));
        assertEquals((long) body.length, ((Long) out.get("size")).longValue());
        assertEquals("smc", out.get("format"));
        String sha = String.valueOf(out.get("sha256"));
        assertEquals(64, sha.length());
        assertTrue(storage.objects.containsKey("roms/games/" + gameId + "/game.smc"));

        GameFullRow row = data.mapper(GameMapper.class).selectFullById(gameId);
        assertEquals(sha, row.romSha256());
        assertEquals((long) body.length, row.romSize().longValue());
        assertEquals("smc", row.romFormat());
    }

    @Test
    void sha256MismatchIsConflict() {
        String gameId = createOwnGame(7L, "ROM 游戏2");
        byte[] body = "hello".getBytes(java.nio.charset.StandardCharsets.UTF_8);
        ApiException mismatch = assertThrows(ApiException.class,
                () -> roms.upload(7L, gameId, body, "0".repeat(64), null, "a.bin"));
        assertEquals(ErrorCode.CONFLICT, mismatch.code(), "sha256 不一致应 409");
        assertTrue(storage.objects.isEmpty(), "校验失败不得写入对象");

        // 正确 sha256（大小写不敏感）应通过
        String sha = LobbyRomService.sha256Hex(body);
        assertNotNull(roms.upload(7L, gameId, body, sha.toUpperCase(java.util.Locale.ROOT), (long) body.length, "a.bin"));
    }

    @Test
    void sha256HexMatchesKnownVectorAfterHexFormatSwap() {
        // 第279轮·BE-04：手搓 forDigit 循环 → JDK HexFormat 后输出逐字节一致（存量 ROM 校验和仍可校验）
        assertEquals("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
                LobbyRomService.sha256Hex("hello".getBytes(java.nio.charset.StandardCharsets.UTF_8)));
    }

    @Test
    void sizeMismatchIsConflict() {
        String gameId = createOwnGame(7L, "ROM 游戏3");
        byte[] body = "hello".getBytes(java.nio.charset.StandardCharsets.UTF_8);
        ApiException mismatch = assertThrows(ApiException.class,
                () -> roms.upload(7L, gameId, body, null, 999L, "a.bin"));
        assertEquals(ErrorCode.CONFLICT, mismatch.code());
    }

    @Test
    void uploadRequiresOwnerAndNonEmptyBody() {
        String gameId = createOwnGame(7L, "ROM 游戏4");
        // 非属主=不可见=404（与库端点可见性口径一致，不泄露存在性）
        ApiException foreign = assertThrows(ApiException.class,
                () -> roms.upload(8L, gameId, "x".getBytes(), null, null, "a.bin"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code());

        // 全局条目无属主 → 403
        String globalId = UUID.randomUUID().toString();
        data.mapper(GameMapper.class).insertFull(new GameFullRow(globalId, null, "全局", "全局",
                null, null, null, null, 1L, false, Instant.now(), null, "manual", null, null, null, null, null));
        ApiException global = assertThrows(ApiException.class,
                () -> roms.upload(7L, globalId, "x".getBytes(), null, null, "a.bin"));
        assertEquals(ErrorCode.FORBIDDEN, global.code(), "全局条目无属主，不得上传");

        ApiException empty = assertThrows(ApiException.class,
                () -> roms.upload(7L, gameId, new byte[0], null, null, "a.bin"));
        assertEquals(ErrorCode.BAD_REQUEST, empty.code());
    }

    @Test
    void romInfoPresignAndVerifyAndDelete() {
        String gameId = createOwnGame(7L, "ROM 游戏5");
        byte[] body = "payload".getBytes(java.nio.charset.StandardCharsets.UTF_8);
        Map<String, Object> uploaded = roms.upload(7L, gameId, body, null, null, "data.zip");

        Map<String, Object> info = roms.romInfo(7L, gameId);
        assertTrue(String.valueOf(info.get("url")).contains("roms/games/"), "presign URL 应含对象键");
        assertEquals(uploaded.get("sha256"), info.get("sha256"));
        assertEquals(900L, ((Long) info.get("expiresIn")).longValue(), "默认 presign TTL 900 秒");

        Map<String, Object> verify = roms.romVerify(7L, gameId);
        assertEquals(true, verify.get("exists"));
        assertEquals(uploaded.get("objectKey"), verify.get("objectKey"));

        // 无 ROM → 404 / exists=false
        String emptyGame = createOwnGame(7L, "无 ROM");
        assertThrows(ApiException.class, () -> roms.romInfo(7L, emptyGame));
        assertEquals(false, roms.romVerify(7L, emptyGame).get("exists"));

        // 删除：清字段 + 删对象
        Map<String, Object> deleted = roms.deleteRom(7L, false, gameId);
        assertEquals("deleted", deleted.get("status"));
        assertEquals(1, storage.deleteCalls);
        GameFullRow row = data.mapper(GameMapper.class).selectFullById(gameId);
        assertEquals(null, row.romObjectKey());
        assertEquals(null, row.romSha256());
    }

    @Test
    void degradedStorageRejectsWrites() {
        storage.degraded = true;
        String gameId = createOwnGame(7L, "ROM 游戏6");
        ApiException failure = assertThrows(ApiException.class,
                () -> roms.upload(7L, gameId, "x".getBytes(), null, null, "a.bin"));
        assertEquals(ErrorCode.INTERNAL, failure.code());
    }
}
