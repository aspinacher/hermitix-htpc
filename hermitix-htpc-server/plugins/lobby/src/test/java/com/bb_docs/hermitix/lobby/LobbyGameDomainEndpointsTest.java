package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.EmulatorTemplateMapper;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.mapper.PackageMapper;
import com.bb_docs.hermitix.lobby.model.PackageReleaseRow;
import com.bb_docs.hermitix.lobby.model.PackageRow;
import com.bb_docs.hermitix.lobby.model.TemplateReleaseRow;
import com.bb_docs.hermitix.lobby.service.LobbyDeviceService;
import com.bb_docs.hermitix.lobby.service.LobbyEmulatorProfileService;
import com.bb_docs.hermitix.lobby.service.LobbyGameLibraryService;
import com.bb_docs.hermitix.lobby.service.LobbyPackageService;
import com.bb_docs.hermitix.lobby.service.LobbyRomConfig;
import com.bb_docs.hermitix.lobby.service.LobbyRomService;
import com.bb_docs.hermitix.lobby.service.LobbyRoomService;
import com.bb_docs.hermitix.lobby.service.LobbyRoomWsHandler;
import com.bb_docs.hermitix.lobby.service.SteamAppDetailsProvider;
import com.bb_docs.hermitix.lobby.service.SteamProxyService;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 游戏域端点主路径集成（契约九节验收口径 1：H2 跑通全部新端点主路径）。
 * 模式同 book BookOwnershipTest：真实 DataAccess + 真实路由装配 + 直调 handler；
 * 路由键为模板路径（同 book 测试口径），pathVars 单独传。
 */
class LobbyGameDomainEndpointsTest {

    private DataAccess data;
    private LobbyTestRouter router;
    private LobbyTestAuthService auth;
    private LobbyRomServiceTest.StubRomStorage romStorage;

    @BeforeEach
    void setUp() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        data = DataAccess.start(DataPluginConfig.of("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1"));
        data.registerMappers(LobbyMappers.all());
        data.assertMappersRegistered(LobbyMappers.all());
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_lobby_ep_test");

        auth = new LobbyTestAuthService();
        auth.setCurrent(LobbyTestAuthService.principal("7", false));

        LobbyPackageService packages = new LobbyPackageService(data);
        SteamAppDetailsProvider steamStub = new SteamAppDetailsProvider() {
            @Override public Map<String, Object> appDetails(String appId) {
                return Map.of("appId", appId, "name", "端点导入游戏", "shortDescription", "s",
                        "headerImage", "h", "releaseDate", "2004-02-12");
            }
        };
        LobbyGameLibraryService library = new LobbyGameLibraryService(data, steamStub);
        LobbyDeviceService devices = new LobbyDeviceService(data);
        LobbyEmulatorProfileService profiles = new LobbyEmulatorProfileService(data);
        LobbyRoomService rooms = new LobbyRoomService(data);
        LobbyRoomWsHandler roomWs = new LobbyRoomWsHandler(auth, rooms);
        rooms.setEventSink(roomWs);
        romStorage = new LobbyRomServiceTest.StubRomStorage();
        LobbyRomService roms = new LobbyRomService(data, LobbyRomConfig.empty(), romStorage);

        router = new LobbyTestRouter();
        LobbyEndpoints.register(router, new LobbyEndpoints.Ctx(
                null, null, packages, null, data.mapper(EmulatorTemplateMapper.class),
                auth, "0.1.0-test", null, new SteamProxyService(),
                library, devices, roms, rooms, roomWs, profiles));
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private LobbyTestExchange invoke(String method, String templatePath, Map<String, String> pathVars,
                                     String query, String bodyJson, String userId) throws Exception {
        auth.setCurrent(LobbyTestAuthService.principal(userId, "admin".equals(userId)));
        LobbyTestRouter.Route route = router.route(method, templatePath);
        assertNotNull(route, "路由必须注册: " + method + " " + templatePath);
        LobbyTestExchange exchange = new LobbyTestExchange(method, templatePath, pathVars, query, bodyJson);
        route.handler().handle(exchange);
        return exchange;
    }

    private LobbyTestExchange invokeRaw(String method, String templatePath, Map<String, String> pathVars,
                                        String query, byte[] body, String userId) throws Exception {
        auth.setCurrent(LobbyTestAuthService.principal(userId, false));
        LobbyTestRouter.Route route = router.route(method, templatePath);
        assertNotNull(route, "路由必须注册: " + method + " " + templatePath);
        LobbyTestExchange exchange = new LobbyTestExchange(method, templatePath, pathVars, query, body);
        route.handler().handle(exchange);
        return exchange;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> bodyOf(LobbyTestExchange e) {
        return (Map<String, Object>) ((LobbyTestExchange.CapturedResponse) e.response()).body();
    }

    private static Object bodyRaw(LobbyTestExchange e) {
        return ((LobbyTestExchange.CapturedResponse) e.response()).body();
    }

    @SuppressWarnings("unchecked")
    private static List<Map<String, Object>> listOf(Object value) {
        return (List<Map<String, Object>>) value;
    }

    @Test
    void gameCrudMainPath() throws Exception {
        LobbyTestExchange created = invoke("POST", "/api/games", Map.of(), null,
                "{\"title\":\"端点游戏\",\"systemName\":\"NES\"}", "7");
        assertEquals(201, ((LobbyTestExchange.CapturedResponse) created.response()).status());
        String id = String.valueOf(bodyOf(created).get("id"));
        assertEquals("manual", bodyOf(created).get("source"));

        LobbyTestExchange list = invoke("GET", "/api/games", Map.of(), "limit=10", null, "7");
        assertEquals(200, ((LobbyTestExchange.CapturedResponse) list.response()).status());
        Map<String, Object> page = bodyOf(list);
        assertTrue(listOf(page.get("items")).stream().anyMatch(i -> id.equals(i.get("id"))));

        assertEquals("端点游戏", bodyOf(invoke("GET", "/api/games/{id}", Map.of("id", id), null, null, "7")).get("title"));

        LobbyTestExchange updated = invoke("PUT", "/api/games/{id}", Map.of("id", id), null,
                "{\"title\":\"端点游戏2\"}", "7");
        assertEquals("端点游戏2", bodyOf(updated).get("title"));

        assertEquals("playing", bodyOf(invoke("POST", "/api/games/{id}/status", Map.of("id", id), null,
                "{\"status\":\"playing\"}", "7")).get("status"));
        assertEquals(60L, ((Number) bodyOf(invoke("POST", "/api/games/{id}/play", Map.of("id", id), null,
                "{\"seconds\":60}", "7")).get("playSeconds")).longValue());

        // 他人不可见
        ApiException foreign = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/games/{id}", Map.of("id", id), null, null, "8"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code());

        invoke("DELETE", "/api/games/{id}", Map.of("id", id), null, null, "7");
        ApiException gone = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/games/{id}", Map.of("id", id), null, null, "7"));
        assertEquals(ErrorCode.NOT_FOUND, gone.code(), "软删后不可见");
    }

    @Test
    void steamImportEndpoint() throws Exception {
        LobbyTestExchange out = invoke("POST", "/api/games/import-steam", Map.of(), null,
                "{\"appid\":\"420\"}", "7");
        Map<String, Object> body = bodyOf(out);
        assertEquals(true, body.get("imported"));
        @SuppressWarnings("unchecked")
        Map<String, Object> game = (Map<String, Object>) body.get("game");
        assertEquals("端点导入游戏", game.get("title"));

        // 去重：再导 → imported=false
        assertEquals(false, bodyOf(invoke("POST", "/api/games/import-steam", Map.of(), null,
                "{\"url\":\"https://store.steampowered.com/app/420/\"}", "7")).get("imported"));

        // 批量
        Map<String, Object> batch = bodyOf(invoke("POST", "/api/games/import-steam/batch", Map.of(), null,
                "{\"appids\":[\"420\"]}", "7"));
        assertEquals(1, listOf(batch.get("results")).size());
    }

    @Test
    void favoritesAndTagsEndpoints() throws Exception {
        String id = String.valueOf(bodyOf(invoke("POST", "/api/games", Map.of(), null,
                "{\"title\":\"收藏游戏\"}", "7")).get("id"));
        invoke("POST", "/api/games/{id}/favorite", Map.of("id", id), null, null, "7");
        assertTrue(listOf(bodyRaw(invoke("GET", "/api/favorites", Map.of(), null, null, "7"))).stream()
                .anyMatch(f -> id.equals(f.get("gameId")) && !Boolean.TRUE.equals(f.get("deleted"))));

        String tagId = String.valueOf(bodyOf(invoke("POST", "/api/tags", Map.of(), null,
                "{\"name\":\"端点标签\",\"color\":\"#fff\"}", "7")).get("id"));
        invoke("POST", "/api/games/{id}/tags", Map.of("id", id), null, "{\"tagId\":\"" + tagId + "\"}", "7");
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> tags = (List<Map<String, Object>>) bodyOf(
                invoke("GET", "/api/games/{id}", Map.of("id", id), null, null, "7")).get("tags");
        assertEquals(1, tags.size());

        invoke("DELETE", "/api/games/{id}/tags/{tagId}", Map.of("id", id, "tagId", tagId), null, null, "7");
        invoke("DELETE", "/api/games/{id}/favorite", Map.of("id", id), null, null, "7");
    }

    @Test
    void deviceEndpoints() throws Exception {
        Map<String, Object> registered = bodyOf(invoke("POST", "/api/devices/register", Map.of(), null,
                "{\"name\":\"端点设备\",\"os\":\"linux\"}", "7"));
        String id = String.valueOf(registered.get("id"));
        assertEquals("端点设备", registered.get("name"));

        invoke("POST", "/api/devices/{id}/cache", Map.of("id", id), null,
                "{\"cores\":[{\"templateId\":\"tpl-ra-win\",\"version\":\"1.16\"}]}", "7");
        List<Map<String, Object>> devices = listOf(bodyRaw(invoke("GET", "/api/devices", Map.of(), null, null, "7")));
        assertEquals(1, devices.size());
        assertEquals(1, listOf(devices.get(0).get("cachedCores")).size());

        // 他人删除 → 403（invoke 内部按 userId 设置 Principal）
        ApiException foreign = assertThrows(ApiException.class,
                () -> invokeRaw("DELETE", "/api/devices/{id}", Map.of("id", id), null, new byte[0], "8"));
        assertEquals(ErrorCode.FORBIDDEN, foreign.code());

        invoke("DELETE", "/api/devices/{id}", Map.of("id", id), null, null, "7");
        assertEquals(0, listOf(bodyRaw(invoke("GET", "/api/devices", Map.of(), null, null, "7"))).size());
    }

    @Test
    void roomEndpoints() throws Exception {
        Map<String, Object> created = bodyOf(invoke("POST", "/api/rooms", Map.of(), null, "{}", "7"));
        String code = String.valueOf(created.get("code"));
        assertTrue(code.matches("\\d{6}"));

        assertTrue(listOf(bodyRaw(invoke("GET", "/api/rooms", Map.of(), null, null, "7"))).stream()
                .anyMatch(r -> code.equals(r.get("code"))));

        assertEquals(code, bodyOf(invoke("GET", "/api/rooms/{code}", Map.of("code", code), null, null, "7")).get("code"));
        invoke("POST", "/api/rooms/{code}/join", Map.of("code", code), null, null, "8");
        bodyOf(invoke("POST", "/api/rooms/{code}/ready", Map.of("code", code), null, "{\"ready\":true}", "7"));
        assertEquals("playing", bodyOf(invoke("POST", "/api/rooms/{code}/ready", Map.of("code", code), null,
                "{\"ready\":true}", "8")).get("status"), "双方 ready → playing");

        assertNotNull(bodyOf(invoke("POST", "/api/rooms/{code}/heartbeat", Map.of("code", code), null, null, "7")));
        assertEquals("ended", bodyOf(invoke("POST", "/api/rooms/{code}/end", Map.of("code", code), null, null, "7")).get("status"));
    }

    @Test
    void romEndpoints() throws Exception {
        String id = String.valueOf(bodyOf(invoke("POST", "/api/games", Map.of(), null,
                "{\"title\":\"ROM 游戏\"}", "7")).get("id"));
        byte[] content = "rom-bytes".getBytes(StandardCharsets.UTF_8);
        Map<String, Object> uploaded = bodyOf(invokeRaw("POST", "/api/games/{id}/rom",
                Map.of("id", id), "filename=game.smc", content, "7"));
        assertTrue(String.valueOf(uploaded.get("objectKey")).endsWith("games/" + id + "/game.smc"));

        Map<String, Object> info = bodyOf(invoke("GET", "/api/games/{id}/rom", Map.of("id", id), null, null, "7"));
        assertTrue(String.valueOf(info.get("url")).contains("roms/"));

        assertEquals(true, bodyOf(invoke("GET", "/api/games/{id}/rom/verify", Map.of("id", id), null, null, "7")).get("exists"));

        invoke("DELETE", "/api/games/{id}/rom", Map.of("id", id), null, null, "7");
        ApiException gone = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/games/{id}/rom", Map.of("id", id), null, null, "7"));
        assertEquals(ErrorCode.NOT_FOUND, gone.code());
    }

    @Test
    void adminPackageAndTemplateEndpoints() throws Exception {
        // 建包 + release（响应为 record，直接取字段）
        PackageRow pkg = (PackageRow) ((LobbyTestExchange.CapturedResponse) invoke("POST", "/api/admin/packages",
                Map.of(), null, "{\"name\":\"RetroArch 安装包\",\"kind\":\"emulator\",\"license\":\"MIT\"}", "admin").response()).body();
        String packageId = pkg.id();
        PackageReleaseRow release = (PackageReleaseRow) ((LobbyTestExchange.CapturedResponse) invoke(
                "POST", "/api/admin/packages/{id}/releases", Map.of("id", packageId), null,
                "{\"version\":\"1.0.0\",\"channel\":\"stable\",\"os\":\"windows\",\"arch\":\"x64\",\"format\":\"exe\",\"sha256\":\"abc\",\"size\":100,\"url\":\"http://x/a.exe\"}", "admin").response()).body();
        String releaseId = release.id();

        // 绑定模板
        invoke("PUT", "/api/admin/emulators/templates/{id}/package", Map.of("id", "tpl-ra-win"), null,
                "{\"packageId\":\"" + packageId + "\"}", "admin");

        // 模板列表带 releaseCount
        List<Map<String, Object>> templates = listOf(bodyRaw(invoke("GET", "/api/emulators/templates", Map.of(), null, null, "7")));
        Map<String, Object> raWin = templates.stream().filter(tp -> "tpl-ra-win".equals(tp.get("id"))).findFirst().orElseThrow();
        assertEquals(1, ((Number) raWin.get("releaseCount")).intValue());

        // 模板 releases（响应为 TemplateReleaseRow record 列表）
        @SuppressWarnings("unchecked")
        List<TemplateReleaseRow> releases = (List<TemplateReleaseRow>) bodyRaw(invoke(
                "GET", "/api/emulators/templates/{id}/releases", Map.of("id", "tpl-ra-win"), null, null, "7"));
        assertEquals(1, releases.size());
        assertEquals(packageId, releases.get(0).packageId());

        // artifact 更新
        Map<String, Object> artifact = bodyOf(invoke("PUT", "/api/admin/packages/releases/{releaseId}/artifact",
                Map.of("releaseId", releaseId), null,
                "{\"url\":\"http://x/b.exe\",\"sha256\":\"def\",\"size\":200,\"format\":\"zip\"}", "admin"));
        assertEquals("updated", artifact.get("status"));
        assertEquals("http://x/b.exe", artifact.get("url"));
        assertEquals("zip", artifact.get("format"));

        // 删包级联
        assertEquals("deleted", bodyOf(invoke("DELETE", "/api/admin/packages/{id}", Map.of("id", packageId),
                null, null, "admin")).get("status"));
        assertEquals(0, data.mapper(PackageMapper.class).selectPackages().stream()
                .filter(p -> packageId.equals(p.id())).count());

        // 覆盖矩阵
        Map<String, Object> coverage = bodyOf(invoke("GET", "/api/admin/devices/coverage", Map.of(), null, null, "admin"));
        assertNotNull(coverage.get("devices"));
        assertNotNull(coverage.get("templates"));
    }

    @Test
    void profileEndpoints() throws Exception {
        Map<String, Object> fromTemplate = bodyOf(invoke("POST", "/api/emulator-profiles/from-template", Map.of(), null,
                "{\"templateId\":\"tpl-ra-win\"}", "7"));
        String id = String.valueOf(fromTemplate.get("id"));
        assertEquals("RetroArch", fromTemplate.get("name"));

        Map<String, Object> dryRun = bodyOf(invoke("POST", "/api/emulator-profiles/{id}/dry-run", Map.of("id", id),
                null, "{\"romPath\":\"r.nes\",\"corePath\":\"c.dll\"}", "7"));
        assertEquals(true, dryRun.get("ok"));
        assertTrue(String.valueOf(dryRun.get("command")).contains("r.nes"));

        assertEquals(1, listOf(bodyRaw(invoke("GET", "/api/emulator-profiles", Map.of(), null, null, "7"))).size());
    }
}
