package com.bb_docs.hermitix.config;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Function;

import static org.junit.jupiter.api.Assertions.*;

/**
 * YamlConfigService 单测（CP-2）：yml 解析 / env 覆盖 / 命名空间隔离与越界拒绝 /
 * onChange 触发与注销 / 默认值 / 大小写与横线转换。
 * 环境变量经 Function 注入（System.getenv 不可变，注入保证可重复、不依赖外部机器环境）。
 */
class YamlConfigServiceTest {

    @TempDir
    Path tmp;

    private static final String YML = """
            server:
              port: 8080
              db:
                url: jdbc:mysql://localhost:3306/hermitix
            plugins:
              media:
                db:
                  url: jdbc:mysql://localhost:3306/hermitix_media
                  pool: 10
                s3:
                  bucket: hermitix-media
                  public-endpoint: ""
              lobby:
                greeting: hello
            """;

    private Path writeYml(String content) throws IOException {
        Path f = tmp.resolve("application.yml");
        Files.writeString(f, content);
        return f;
    }

    private static Function<String, String> envOf(Map<String, String> map) {
        return map::get;
    }

    private static Map<String, String> mapOf(String... kv) {
        Map<String, String> m = new LinkedHashMap<>();
        for (int i = 0; i < kv.length; i += 2) {
            m.put(kv[i], kv[i + 1]);
        }
        return m;
    }

    // 1. yml 解析：嵌套 flatten、server/plugins 分层、数值转字符串

    @Test
    void loadsYmlAndFlattensNestedKeys() throws Exception {
        Path f = writeYml(YML);
        YamlConfigService svc = YamlConfigService.load(f, envOf(Map.of()), List.of());

        assertEquals(Optional.of("8080"), svc.get("media", "server.port"));
        assertEquals(Optional.of("jdbc:mysql://localhost:3306/hermitix"), svc.get("media", "server.db.url"));
        // 相对键归属自身命名空间；全键形态等价
        assertEquals(Optional.of("jdbc:mysql://localhost:3306/hermitix_media"), svc.get("media", "db.url"));
        assertEquals(Optional.of("jdbc:mysql://localhost:3306/hermitix_media"), svc.get("media", "plugins.media.db.url"));
        assertEquals(Optional.of("hermitix-media"), svc.get("media", "s3.bucket"));
        assertEquals(Optional.of("10"), svc.get("media", "db.pool"));
        assertEquals(Optional.of("hello"), svc.get("lobby", "greeting"));
    }

    @Test
    void missingYmlStartsWithEmptyBaselineAndWarns() throws Exception {
        Path missing = tmp.resolve("nope").resolve("application.yml");
        YamlConfigService svc = YamlConfigService.load(missing, envOf(Map.of()), List.of());
        assertEquals(Optional.empty(), svc.get("media", "db.url"));
        assertEquals("fallback", svc.get("media", "db.url", "fallback"));
        assertTrue(svc.snapshot().isEmpty());
    }

    @Test
    void rejectsNonMappingRoot() throws Exception {
        Path f = writeYml("""
                - a
                - b
                """);
        IllegalStateException ex = assertThrows(IllegalStateException.class,
                () -> YamlConfigService.load(f, envOf(Map.of()), List.of()));
        assertTrue(ex.getMessage().contains("root must be a mapping"));
    }

    // 2. 环境变量覆盖：全名/短名/优先级

    @Test
    void envOverridesYmlWithFullAndShortNames() throws Exception {
        Path f = writeYml(YML);
        // 全名 PLUGINS_MEDIA_DB_URL 优先；短名 DB_URL 同样可覆盖
        YamlConfigService svc = YamlConfigService.load(f,
                envOf(mapOf("PLUGINS_MEDIA_DB_URL", "jdbc:mysql://env-full/hermitix_media",
                        "DB_URL", "jdbc:mysql://env-short/hermitix_media")),
                List.of());
        assertEquals(Optional.of("jdbc:mysql://env-full/hermitix_media"), svc.get("media", "db.url"));

        // 仅短名存在时短名生效（原 media/lobby 的容器 env 风格）
        YamlConfigService svc2 = YamlConfigService.load(f,
                envOf(mapOf("DB_URL", "jdbc:mysql://env-short/hermitix_media")),
                List.of());
        assertEquals(Optional.of("jdbc:mysql://env-short/hermitix_media"), svc2.get("media", "db.url"));

        // 无 env 时回落 yml
        YamlConfigService svc3 = YamlConfigService.load(f, envOf(mapOf()), List.of());
        assertEquals(Optional.of("jdbc:mysql://localhost:3306/hermitix_media"), svc3.get("media", "db.url"));
    }

    @Test
    void envOverridesServerNamespace() throws Exception {
        Path f = writeYml(YML);
        // server.port 的全名 SERVER_PORT 优先；短名 PORT 回退（容器平台惯例）
        YamlConfigService svc = YamlConfigService.load(f,
                envOf(mapOf("SERVER_PORT", "9090", "PORT", "7070")),
                List.of());
        assertEquals(Optional.of("9090"), svc.get("media", "server.port"));

        YamlConfigService svc2 = YamlConfigService.load(f, envOf(mapOf("PORT", "7070")), List.of());
        assertEquals(Optional.of("7070"), svc2.get("media", "server.port"));
    }

    // 3. 大小写与横线转换

    @Test
    void toEnvNameConvertsDotHyphenAndUppercases() {
        assertEquals("DB_URL", YamlConfigService.toEnvName("db.url"));
        assertEquals("S3_PUBLIC_ENDPOINT", YamlConfigService.toEnvName("s3.public-endpoint"));
        assertEquals("SERVER_PORT", YamlConfigService.toEnvName("server.port"));
        assertEquals("PLUGINS_MEDIA_S3_PUBLIC_ENDPOINT",
                YamlConfigService.toEnvName("plugins.media.s3.public-endpoint"));
        assertEquals("HERMITIX_PLUGINS_DIR", YamlConfigService.toEnvName("hermitix-plugins-dir"));
        assertEquals("DB_URL", YamlConfigService.toEnvName("DB_URL"));
    }

    @Test
    void hyphenatedYmlKeyIsOverriddenByUnderscoreEnv() throws Exception {
        Path f = writeYml(YML);
        // yml 中 public-endpoint 为空串；env S3_PUBLIC_ENDPOINT（横线变下划线大写）注入覆盖
        YamlConfigService svc = YamlConfigService.load(f,
                envOf(mapOf("S3_PUBLIC_ENDPOINT", "https://s3.example.com")),
                List.of());
        assertEquals(Optional.of("https://s3.example.com"), svc.get("media", "s3.public-endpoint"));

        // 无 env：空串仍是合法配置值（Optional present）
        YamlConfigService svc2 = YamlConfigService.load(f, envOf(mapOf()), List.of());
        Optional<String> raw = svc2.get("media", "s3.public-endpoint");
        assertTrue(raw.isPresent());
        assertEquals("", raw.get());
    }

    // 4. 命名空间隔离 / 越界拒绝

    @Test
    void rejectsForeignPluginNamespace() throws Exception {
        Path f = writeYml(YML);
        YamlConfigService svc = YamlConfigService.load(f, envOf(mapOf()), List.of());

        // 越界：读其他插件命名空间（键形态带 plugins.<other>. 前缀或完整他人键）
        assertThrows(IllegalStateException.class, () -> svc.get("media", "plugins.lobby.db.url"));
        assertThrows(IllegalStateException.class, () -> svc.get("media", "plugins.health.pool"));
        assertThrows(IllegalStateException.class, () -> svc.get("media", "plugins.media"));           // 无尾点
        assertThrows(IllegalStateException.class, () -> svc.get("media", "plugins.otherthing.x"));   // 前缀混淆
        assertThrows(IllegalStateException.class, () -> svc.get("media", "plugins.otherthing.x", "d")); // 默认值重载同理

        // 白名单：自身命名空间（全键/相对键）与 server.* 公共层
        assertDoesNotThrow(() -> svc.get("media", "server.port"));
        assertDoesNotThrow(() -> svc.get("media", "server.db.url"));
        assertDoesNotThrow(() -> svc.get("media", "db.url"));
        assertDoesNotThrow(() -> svc.get("media", "plugins.media.db.url"));
        assertDoesNotThrow(() -> svc.get("lobby", "plugins.lobby.greeting"));
    }

    @Test
    void rejectsBlankArguments() throws Exception {
        Path f = writeYml(YML);
        YamlConfigService svc = YamlConfigService.load(f, envOf(mapOf()), List.of());
        assertThrows(IllegalArgumentException.class, () -> svc.get("media", ""));
        assertThrows(IllegalArgumentException.class, () -> svc.get("media", null));
        assertThrows(IllegalArgumentException.class, () -> svc.get(" ", "db.url"));
        assertThrows(IllegalArgumentException.class, () -> svc.get(null, "db.url"));
        assertThrows(IllegalArgumentException.class, () -> svc.namespace(""));
    }

    // 5. 默认值 / Optional 语义

    @Test
    void defaultsApplyToAbsentKeys() throws Exception {
        Path f = writeYml(YML);
        YamlConfigService svc = YamlConfigService.load(f, envOf(mapOf()), List.of());

        assertEquals(Optional.empty(), svc.get("media", "nope.missing"));
        assertEquals("fallback", svc.get("media", "nope.missing", "fallback"));
        assertNotEquals("fallback", svc.get("media", "db.url", "fallback"));

        // env-only 注入：yml 未声明的键，env 有值即可读（容器 Secret 注入）
        YamlConfigService svc2 = YamlConfigService.load(f,
                envOf(mapOf("PLUGINS_MEDIA_S3_SECRET_KEY", "ak")),
                List.of());
        assertEquals(Optional.of("ak"), svc2.get("media", "s3.secret-key"));
    }

    // 6. namespace 全量视图

    @Test
    void namespaceViewHasOwnKeysOnlyAndHonorsEnv() throws Exception {
        Path f = writeYml(YML);
        YamlConfigService svc = YamlConfigService.load(f,
                envOf(mapOf("PLUGINS_MEDIA_DB_URL", "jdbc:mysql://env-full/hermitix_media")),
                List.of());

        Map<String, String> ns = svc.namespace("media");
        assertTrue(ns.containsKey("plugins.media.db.url"));
        assertTrue(ns.containsKey("plugins.media.s3.bucket"));
        assertTrue(ns.containsKey("plugins.media.s3.public-endpoint"));
        assertFalse(ns.containsKey("server.port"));
        assertFalse(ns.containsKey("plugins.lobby.greeting"));
        // env 覆盖生效
        assertEquals("jdbc:mysql://env-full/hermitix_media", ns.get("plugins.media.db.url"));
        assertEquals("hermitix-media", ns.get("plugins.media.s3.bucket"));

        // 不可修改视图
        assertThrows(UnsupportedOperationException.class,
                () -> ns.put("plugins.media.x", "y"));

        // lobby 命名空间互不污染
        Map<String, String> lobby = svc.namespace("lobby");
        assertEquals(1, lobby.size());
        assertEquals("hello", lobby.get("plugins.lobby.greeting"));
    }

    // 7. onChange 触发 / 命名空间分发 / server 广播

    @Test
    void onChangeFiresForOwnNamespaceAndBroadcastsServer() throws Exception {
        Path f = writeYml(YML);
        YamlConfigService svc = YamlConfigService.load(f, envOf(mapOf()), List.of());

        AtomicInteger media1 = new AtomicInteger();
        AtomicInteger media2 = new AtomicInteger();
        AtomicInteger lobby = new AtomicInteger();
        AutoCloseable r1 = svc.onChange("media", media1::incrementAndGet);
        svc.onChange("media", media2::incrementAndGet);
        svc.onChange("lobby", lobby::incrementAndGet);

        // 插件命名空间变更只通知归属插件
        svc.set("plugins.media.s3.bucket", "hermitix-media-2");
        assertEquals(1, media1.get());
        assertEquals(1, media2.get());
        assertEquals(0, lobby.get());
        // 读得到新值（内存实现即时生效）
        assertEquals(Optional.of("hermitix-media-2"), svc.get("media", "s3.bucket"));

        // server.* 变更广播全部插件监听
        svc.set("server.port", "9999");
        assertEquals(2, media1.get());
        assertEquals(2, media2.get());
        assertEquals(1, lobby.get());

        // remove 同样触发
        svc.remove("plugins.media.s3.bucket");
        assertEquals(3, media1.get());
        assertEquals(1, lobby.get()); // media 命名空间变更不波及 lobby

        r1.close();
    }

    @Test
    void onChangeUnregisterStopsDeliveryAndIsIdempotent() throws Exception {
        Path f = writeYml(YML);
        YamlConfigService svc = YamlConfigService.load(f, envOf(mapOf()), List.of());

        AtomicInteger hits = new AtomicInteger();
        AutoCloseable reg = svc.onChange("media", hits::incrementAndGet);

        svc.set("plugins.media.s3.bucket", "a");
        assertEquals(1, hits.get());

        reg.close();
        reg.close(); // 重复注销幂等，无异常

        svc.set("plugins.media.s3.bucket", "b");
        assertEquals(1, hits.get()); // 注销后不再触发
    }

    // 8. FP-C21 必填项快速失败

    @Test
    void requiredKeysFailFastWhenMissing() throws Exception {
        Path f = writeYml(YML);
        // 存在的键通过
        YamlConfigService ok = YamlConfigService.load(f, envOf(mapOf()), List.of("server.port", "plugins.media.db.url"));
        assertEquals("8080", ok.get("media", "server.port").orElseThrow());

        // 缺失键快速失败
        IllegalStateException ex = assertThrows(IllegalStateException.class,
                () -> YamlConfigService.load(f, envOf(mapOf()), List.of("server.port", "plugins.media.db.password")));
        assertTrue(ex.getMessage().contains("plugins.media.db.password"));

        // env-only 可满足必填（Secret 注入场景）
        YamlConfigService envSatisfied = YamlConfigService.load(f,
                envOf(mapOf("PLUGINS_MEDIA_DB_PASSWORD", "s3cret")),
                List.of("plugins.media.db.password"));
        assertEquals(Optional.of("s3cret"), envSatisfied.get("media", "db.password"));
    }

    // 9. reload 重新加载

    @Test
    void reloadReplacesBaselineAndNotifies() throws Exception {
        Path a = writeYml("""
                server:
                  port: "1"
                """);
        YamlConfigService svc = YamlConfigService.load(a, envOf(mapOf()), List.of());

        AtomicInteger hits = new AtomicInteger();
        svc.onChange("media", hits::incrementAndGet);

        Path b = tmp.resolve("reloaded.yml");
        Files.writeString(b, """
                server:
                  port: "2"
                """);
        svc.reload(b);

        assertEquals(Optional.of("2"), svc.get("media", "server.port"));
        assertEquals(1, hits.get()); // reload 广播全部监听
    }
}
