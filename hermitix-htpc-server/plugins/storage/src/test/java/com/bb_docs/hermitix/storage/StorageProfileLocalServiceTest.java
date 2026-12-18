package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ConfigService;
import com.bb_docs.hermitix.storage.mapper.StorageProfileMapper;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第292轮：LOCAL 类型服务层——CRUD + type 校验（LOCAL 无 local_path 拒 / S3 缺 bucket 拒 /
 * 未知 type 拒）+ 相对根受控（storage.local-root）+ safeView 新字段 + 客户端工厂分发。
 * H2 真迁移 + 生产 mapper XML（StorageH2DataAccess 同款夹具）。
 */
class StorageProfileLocalServiceTest {

    private StorageH2DataAccess data;
    private StorageProfiles profiles;
    private final AtomicReference<Map<String, String>> configMap = new AtomicReference<>(Map.of());

    @TempDir
    Path tempRoot;

    @BeforeEach
    void setUp() {
        data = StorageH2DataAccess.start();
        data.migrate(List.of(StorageH2DataAccess.MIGRATION_LOCATION), StorageH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(StorageProfileMapper.class));
        profiles = new StorageProfiles(data, new TestContext(configMap));
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private StorageProfile localProfile(String localPath) {
        StorageProfile p = new StorageProfile();
        p.setName("disk-" + UUID.randomUUID().toString().substring(0, 8));
        p.setScope(StorageProfile.SCOPE_GLOBAL);
        p.setType(StorageProfile.TYPE_LOCAL);
        p.setLocalPath(localPath);
        return p;
    }

    private StorageProfile s3Profile() {
        StorageProfile p = new StorageProfile();
        p.setName("s3-" + UUID.randomUUID().toString().substring(0, 8));
        p.setScope(StorageProfile.SCOPE_GLOBAL);
        p.setEndpoint("http://rustfs:9000");
        p.setBucket("hermitix-media");
        p.setAccessKey("ak");
        p.setSecretKey("sk-super-secret");
        return p;
    }

    // ---------------------------------------------------------------- cases

    @Test
    @DisplayName("LOCAL 建档：S3 字段可空、local_path 落库、目录即建、读回一致")
    void localCreatePersistsWithoutS3Fields() throws Exception {
        Path dir = tempRoot.resolve("photos");
        StorageProfile saved = profiles.save("tester", null, localProfile(dir.toString()));
        assertEquals(StorageProfile.TYPE_LOCAL, saved.getType());
        Optional<StorageProfile> found = profiles.find(saved.getId());
        assertTrue(found.isPresent());
        assertEquals(StorageProfile.TYPE_LOCAL, found.get().getType());
        assertEquals(dir.toString(), found.get().getLocalPath());
        assertNull(found.get().getEndpoint(), "LOCAL 配置 endpoint 可空");
        assertNull(found.get().getBucket(), "LOCAL 配置 bucket 可空");
        assertTrue(Files.isDirectory(dir), "local_path 目录建档即创建");
    }

    @Test
    @DisplayName("type 校验：LOCAL 无 local_path 拒（422）")
    void localWithoutLocalPathRejected() {
        ApiException failure = assertThrows(ApiException.class,
                () -> profiles.save("tester", null, localProfile("  ")));
        assertEquals(ErrorCode.VALIDATION, failure.code());
        assertTrue(failure.getMessage().contains("local_path"), failure.getMessage());
    }

    @Test
    @DisplayName("type 校验：S3 缺 bucket / 缺 endpoint 拒（既有必填口径不变）")
    void s3MissingFieldsRejected() {
        StorageProfile noBucket = s3Profile();
        noBucket.setBucket(" ");
        ApiException failure = assertThrows(ApiException.class, () -> profiles.save("tester", null, noBucket));
        assertEquals(ErrorCode.VALIDATION, failure.code());
        assertTrue(failure.getMessage().contains("endpoint 与 bucket 必填"), failure.getMessage());

        StorageProfile noEndpoint = s3Profile();
        noEndpoint.setEndpoint(null);
        assertThrows(ApiException.class, () -> profiles.save("tester", null, noEndpoint));
    }

    @Test
    @DisplayName("type 校验：未知 type 拒；小写 local 归一为 LOCAL")
    void unknownTypeRejectedAndCaseNormalized() {
        StorageProfile bad = localProfile(tempRoot.toString());
        bad.setType("FTP");
        ApiException failure = assertThrows(ApiException.class, () -> profiles.save("tester", null, bad));
        assertEquals(ErrorCode.VALIDATION, failure.code());

        StorageProfile lower = localProfile(tempRoot.resolve("case").toString());
        lower.setType("local");
        StorageProfile saved = profiles.save("tester", null, lower);
        assertEquals(StorageProfile.TYPE_LOCAL, saved.getType());
    }

    @Test
    @DisplayName("防穿越：local_path 含 .. / 反斜杠一律拒")
    void localPathTraversalRejected() {
        for (String bad : List.of("../evil", "a/../../evil", "sub\\escape", "/绝对路径")) {
            ApiException failure = assertThrows(ApiException.class,
                    () -> profiles.save("tester", null, localProfile(bad)), "must reject: " + bad);
            assertEquals(ErrorCode.VALIDATION, failure.code(), "must reject: " + bad);
        }
    }

    @Test
    @DisplayName("相对 local_path：无 storage.local-root 配置拒；配置后根内可建、根外拒")
    void relativePathControlledByRootConfig() {
        // 无受控根配置 → 相对路径拒绝
        ApiException failure = assertThrows(ApiException.class,
                () -> profiles.save("tester", null, localProfile("photos/album1")));
        assertEquals(ErrorCode.VALIDATION, failure.code());
        assertTrue(failure.getMessage().contains("storage.local-root"), failure.getMessage());

        // 配置受控根 → 根内相对路径可建
        Map<String, String> cfg = new LinkedHashMap<>();
        cfg.put("storage.local-root", tempRoot.toString());
        configMap.set(cfg);
        StorageProfiles withRoot = new StorageProfiles(data, new TestContext(configMap));
        StorageProfile saved = withRoot.save("tester", null, localProfile("photos/album1"));
        assertTrue(Files.isDirectory(tempRoot.resolve("photos/album1")));

        // 根外逃逸（.. 段）仍拒
        ApiException escape = assertThrows(ApiException.class,
                () -> withRoot.save("tester", null, localProfile("../../outside")));
        assertEquals(ErrorCode.VALIDATION, escape.code());
    }

    @Test
    @DisplayName("更新：LOCAL→S3 缺 S3 字段拒；S3→LOCAL 缺 local_path 拒")
    void typeTransitionValidation() {
        StorageProfile local = profiles.save("tester", null,
                localProfile(tempRoot.resolve("t1").toString()));
        StorageProfile toS3 = localProfile(null);
        toS3.setId(local.getId());
        toS3.setType(StorageProfile.TYPE_S3);
        ApiException failure = assertThrows(ApiException.class, () -> profiles.save("tester", local.getId(), toS3));
        assertEquals(ErrorCode.VALIDATION, failure.code());
        assertTrue(failure.getMessage().contains("endpoint 与 bucket 必填"), failure.getMessage());

        StorageProfile s3 = s3Profile();
        s3.setScope("domain:vision"); // global 唯一性：与 LOCAL 配置分 scope
        StorageProfile savedS3 = profiles.save("tester", null, s3);
        StorageProfile toLocal = localProfile(null);
        toLocal.setId(savedS3.getId());
        toLocal.setScope(savedS3.getScope()); // 保持 domain scope（global 唯一性已占），命中 local_path 必填校验
        ApiException back = assertThrows(ApiException.class, () -> profiles.save("tester", savedS3.getId(), toLocal));
        assertEquals(ErrorCode.VALIDATION, back.code());
        assertTrue(back.getMessage().contains("local_path"), back.getMessage());
    }

    @Test
    @DisplayName("safeView：新字段 type/localPath 就位；凭据只写不读纪律不变")
    void safeViewCarriesTypeAndLocalPath() {
        StorageProfile local = profiles.save("tester", null,
                localProfile(tempRoot.resolve("view").toString()));
        Map<String, Object> view = StorageProfiles.safeView(local);
        assertEquals(StorageProfile.TYPE_LOCAL, view.get("type"));
        assertEquals(tempRoot.resolve("view").toString(), view.get("localPath"));
        assertEquals("", view.get("secretKey"), "LOCAL 无凭据——空串而非 ***");

        StorageProfile s3 = s3Profile();
        s3.setScope("domain:vision"); // global 唯一性：同测两条配置需分 scope
        StorageProfile savedS3 = profiles.save("tester", null, s3);
        Map<String, Object> s3View = StorageProfiles.safeView(savedS3);
        assertEquals(StorageProfile.TYPE_S3, s3View.get("type"));
        assertNull(s3View.get("localPath"), "S3 配置 localPath 为 null");
        assertEquals("***", s3View.get("secretKey"), "S3 凭据脱敏不变");
        assertFalse(s3View.containsValue("sk-super-secret"), "secret 值绝不回显");
    }

    @Test
    @DisplayName("test()：LOCAL 目录探测返回 OK+writable；client()：LOCAL 拒供 S3 客户端")
    void testAndClientDispatch() {
        StorageProfile local = profiles.save("tester", null,
                localProfile(tempRoot.resolve("probe").toString()));
        String result = profiles.test(local.getId());
        assertTrue(result.startsWith("OK local="), result);
        assertTrue(result.contains("writable=true"), result);

        ApiException failure = assertThrows(ApiException.class, () -> profiles.client(local.getId()));
        assertEquals(ErrorCode.VALIDATION, failure.code());
        assertTrue(failure.getMessage().contains("LOCAL"), failure.getMessage());
    }

    @Test
    @DisplayName("客户端工厂分发：LOCAL→LocalStorageAccess；S3→StorageAccessImpl（SPI 面不变）")
    void accessFactoryDispatchesByType() {
        StorageProfile local = profiles.save("tester", null,
                localProfile(tempRoot.resolve("dispatch").toString()));
        assertInstanceOf(LocalStorageAccess.class, profiles.access(local));
        StorageProfile s3 = s3Profile();
        s3.setScope("domain:vision"); // global 唯一性：与 LOCAL 配置分 scope
        StorageProfile savedS3 = profiles.save("tester", null, s3);
        assertInstanceOf(StorageProfiles.StorageAccessImpl.class, profiles.access(savedS3));
    }

    // ---------------------------------------------------------------- test doubles

    /** 上下文替身：config 映射可控（storage.local-root / storage.public-base-url）。 */
    private static final class TestContext implements PluginContext {

        private final AtomicReference<Map<String, String>> configMap;

        TestContext(AtomicReference<Map<String, String>> configMap) {
            this.configMap = configMap;
        }

        @Override
        public String pluginId() {
            return "storage-plugin";
        }

        @Override
        public PluginDescriptor descriptor() {
            return new PluginDescriptor("storage-plugin", "StoragePlugin", "0.1.0", "bb_docs",
                    List.of(), "1.0.0");
        }

        @Override
        public Instant startedAt() {
            return Instant.now();
        }

        @Override
        public Router router() {
            throw new UnsupportedOperationException("service test needs no router");
        }

        @Override
        public ConfigService config() {
            return new ConfigService() {
                @Override
                public Optional<String> get(String pluginId, String key) {
                    return Optional.ofNullable(configMap.get().get(key));
                }

                @Override
                public String get(String pluginId, String key, String defaultValue) {
                    return configMap.get().getOrDefault(key, defaultValue);
                }

                @Override
                public Map<String, String> namespace(String pluginId) {
                    return configMap.get();
                }

                @Override
                public AutoCloseable onChange(String pluginId, Runnable listener) {
                    return () -> {
                    };
                }
            };
        }

        @Override
        @SuppressWarnings("unchecked")
        public <T> T service(Class<T> spiType) {
            throw new IllegalStateException("no service: " + spiType);
        }

        @Override
        public void registerService(Class<?> spiType, Object implementation) {
        }

        @Override
        public void unregisterService(Class<?> spiType) {
        }

        @Override
        public EventBus events() {
            return new EventBus() {
                @Override
                public <E extends ServerEvent> void publish(E event) {
                }

                @Override
                public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, Consumer<E> listener) {
                    return () -> {
                    };
                }
            };
        }

        @Override
        public void registerHealth(HealthCheck check) {
        }

        @Override
        public AuthService auth() {
            return null;
        }
    }
}