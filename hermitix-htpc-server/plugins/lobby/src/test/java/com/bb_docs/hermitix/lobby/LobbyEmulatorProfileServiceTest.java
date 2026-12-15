package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper;
import com.bb_docs.hermitix.lobby.service.LobbyEmulatorProfileService;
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

/** 我的模拟器 profiles 回归（契约四节 A2/A3/A4/A6；H2 + V1 模板种子）。 */
class LobbyEmulatorProfileServiceTest {

    private DataAccess data;
    private LobbyEmulatorProfileService profiles;

    @BeforeEach
    void setUp() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        data = DataAccess.start(DataPluginConfig.of("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1"));
        data.registerMappers(LobbyMappers.all());
        data.assertMappersRegistered(LobbyMappers.all());
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_lobby_prof_test");
        profiles = new LobbyEmulatorProfileService(data);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    void createListUpdateDeleteWithJournal() {
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("name", "我的 RetroArch");
        body.put("systemName", "多系统");
        body.put("os", "windows");
        body.put("argsTemplate", "-L {core} {rom}");
        String id = String.valueOf(profiles.create(7L, body).get("id"));
        assertEquals(1, profiles.list(7L).size());

        // journal：emulator_profile upsert（同源原则）
        var journal = data.mapper(SyncJournalMapper.class).selectSnapshotEmulatorProfiles(7L, 10);
        assertEquals(1, journal.size());
        assertEquals("emulator_profile", journal.get(0).entity());
        assertTrue(journal.get(0).payload().contains("args_template"));

        // 更新：null 不改
        profiles.update(7L, id, Map.of("name", "改名"));
        var list = profiles.list(7L);
        assertEquals("改名", list.get(0).get("name"));
        assertEquals("-L {core} {rom}", list.get(0).get("argsTemplate"));

        // 软删
        profiles.delete(7L, id);
        assertEquals(0, profiles.list(7L).size());
        assertThrows(ApiException.class, () -> profiles.update(7L, id, Map.of("name", "x")));

        // 必填校验
        assertThrows(ApiException.class, () -> profiles.create(7L, Map.of("os", "windows")));
    }

    @Test
    void fromTemplateCopiesFieldsAndDefaultsName() {
        Map<String, Object> created = profiles.fromTemplate(7L, "tpl-ra-win", null, "D:/RetroArch/retroarch.exe");
        assertEquals("RetroArch", created.get("name"), "名字默认模板名");
        assertEquals("多系统", created.get("systemName"));
        assertEquals("windows", created.get("os"));
        assertEquals("-L {core} {rom}", created.get("argsTemplate"));
        assertEquals("D:/RetroArch/retroarch.exe", created.get("executablePath"));

        // 自定义名字
        Map<String, Object> named = profiles.fromTemplate(7L, "tpl-mesen-win", "我的 Mesen", null);
        assertEquals("我的 Mesen", named.get("name"));

        assertThrows(ApiException.class, () -> profiles.fromTemplate(7L, "no-such-template", null, null));
    }

    @Test
    void dryRunRendersArgsTemplate() {
        String id = String.valueOf(profiles.fromTemplate(7L, "tpl-ra-win", null, null).get("id"));
        Map<String, Object> out = profiles.dryRun(7L, id, "D:/roms/super.nes", "D:/cores/nes.dll");
        assertEquals(true, out.get("ok"));
        assertEquals("-L D:/cores/nes.dll D:/roms/super.nes", out.get("command"));

        // 缺省渲染：空串占位
        Map<String, Object> partial = profiles.dryRun(7L, id, "game.zip", null);
        assertTrue(String.valueOf(partial.get("command")).contains("game.zip"));

        assertThrows(ApiException.class, () -> profiles.dryRun(8L, id, null, null), "他人 profile 不可 dry-run");
    }
}
