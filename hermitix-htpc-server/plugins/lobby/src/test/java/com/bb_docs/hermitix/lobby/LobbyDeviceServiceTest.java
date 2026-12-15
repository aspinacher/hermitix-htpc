package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.DeviceMapper;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.service.LobbyDeviceService;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 设备注册与覆盖回归（契约五节 A7/A9；H2 真实 mapper）。 */
class LobbyDeviceServiceTest {

    private DataAccess data;
    private LobbyDeviceService devices;

    @BeforeEach
    void setUp() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        data = DataAccess.start(DataPluginConfig.of("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1"));
        data.registerMappers(LobbyMappers.all());
        data.assertMappersRegistered(LobbyMappers.all());
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_lobby_dev_test");
        devices = new LobbyDeviceService(data);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    void registerUpsertAndList() {
        Map<String, Object> created = devices.register(7L, Map.of("name", "客厅盒子", "os", "linux", "arch", "arm64"));
        assertNotNull(created.get("id"), "无 id 应服务端生成");
        String id = String.valueOf(created.get("id"));
        assertEquals("客厅盒子", created.get("name"));

        // 同 id 再注册 → upsert 更新 name/os 并刷新 last_seen
        Map<String, Object> updated = devices.register(7L, Map.of("id", id, "name", "改名盒子", "os", "android"));
        assertEquals("改名盒子", updated.get("name"));
        assertEquals("android", updated.get("os"));
        assertEquals(1, devices.list(7L).size(), "upsert 不得产生第二行");

        // 他人占用同 id → 403
        ApiException foreign = assertThrows(ApiException.class,
                () -> devices.register(8L, Map.of("id", id, "name", "抢占")));
        assertEquals(ErrorCode.FORBIDDEN, foreign.code());

        // name 必填
        assertThrows(ApiException.class, () -> devices.register(7L, Map.of()));
    }

    @Test
    void cacheReportReplacesCoresAndParses() {
        String id = String.valueOf(devices.register(7L, Map.of("name", "设备")).get("id"));
        Map<String, Object> core1 = new LinkedHashMap<>();
        core1.put("templateId", "tpl-ra-win");
        core1.put("version", "1.16");
        devices.reportCache(7L, id, List.of(core1));
        List<Map<String, Object>> listed = devices.list(7L);
        assertEquals(1, listed.size());
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> cores = (List<Map<String, Object>>) listed.get(0).get("cachedCores");
        assertEquals(1, cores.size());
        assertEquals("tpl-ra-win", cores.get(0).get("templateId"));

        // 整体替换语义
        Map<String, Object> core2 = new LinkedHashMap<>();
        core2.put("templateId", "tpl-mesen-win");
        devices.reportCache(7L, id, List.of(core2));
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> coresAfter = (List<Map<String, Object>>) devices.list(7L).get(0).get("cachedCores");
        assertEquals(1, coresAfter.size());
        assertEquals("tpl-mesen-win", coresAfter.get(0).get("templateId"));

        // 非本人 → 403/404
        ApiException foreign = assertThrows(ApiException.class, () -> devices.reportCache(8L, id, List.of()));
        assertTrue(foreign.code() == ErrorCode.FORBIDDEN || foreign.code() == ErrorCode.NOT_FOUND);
    }

    @Test
    void deleteOwnershipAndCoverage() {
        String id = String.valueOf(devices.register(7L, Map.of("name", "设备A", "os", "windows", "arch", "x64")).get("id"));
        devices.register(8L, Map.of("name", "设备B"));

        // 删除他人设备 → 403
        ApiException foreign = assertThrows(ApiException.class, () -> devices.delete(8L, id));
        assertEquals(ErrorCode.FORBIDDEN, foreign.code());
        // 删不存在的 → 404
        ApiException missing = assertThrows(ApiException.class, () -> devices.delete(7L, "no-such"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code());

        devices.delete(7L, id);
        assertEquals(0, devices.list(7L).size());

        // A7 覆盖矩阵：devices + templates
        Map<String, Object> coverage = devices.coverage();
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> deviceRows = (List<Map<String, Object>>) coverage.get("devices");
        assertEquals(1, deviceRows.size(), "只剩 8 号用户的设备B");
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> templates = (List<Map<String, Object>>) coverage.get("templates");
        assertTrue(templates.size() > 30, "模板矩阵应含 V1 种子");
    }
}
