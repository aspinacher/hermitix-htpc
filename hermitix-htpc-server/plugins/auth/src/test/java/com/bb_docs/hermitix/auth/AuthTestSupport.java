package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.auth.mapper.UserCredentialMapper;
import com.bb_docs.hermitix.auth.mapper.UserMapper;
import com.bb_docs.hermitix.auth.mapper.UserRoleMapper;
import com.bb_docs.hermitix.auth.model.UserRow;
import com.password4j.BcryptFunction;
import com.password4j.Password;
import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.util.LinkedHashMap;
import java.util.Map;

/** 装配 AuthServiceImpl 的测试夹具（H2 库内集成，方法同 data-plugin）。 */
final class AuthTestSupport {

    static final String SECRET = "test-secret-0123456789abcdef0123456789abcdef";

    private AuthTestSupport() {
    }

    /** 默认配置 map（启动测试用；不含 tag 相关项）。 */
    static Map<String, String> settings() {
        Map<String, String> settings = new LinkedHashMap<>();
        settings.put("jwt-secret", SECRET);
        settings.put("access-ttl-minutes", "30");
        settings.put("refresh-ttl-days", "14");
        settings.put("registration-open", "true");
        settings.put("pair-ttl-seconds", "60");
        settings.put("pair-rate-limit", "10");
        settings.put("remember-days", "30");
        return settings;
    }

    static AuthPluginConfig config() {
        return config(Map.of());
    }

    static AuthPluginConfig config(Map<String, String> overrides) {
        Map<String, String> settings = new LinkedHashMap<>();
        settings.put("jwt-secret", SECRET);
        settings.put("access-ttl-minutes", "30");
        settings.put("refresh-ttl-days", "14");
        settings.put("registration-open", "true");
        settings.put("pair-ttl-seconds", "60");
        settings.put("pair-rate-limit", "10");
        settings.put("remember-days", "30");
        settings.putAll(overrides);
        return AuthPluginConfig.load(new MapConfigService(settings), AuthPlugin.PLUGIN_ID);
    }

    static AuthServiceImpl service(H2DataSupport.TestDataAccess data) {
        return service(data, config(), null);
    }

    static AuthServiceImpl service(H2DataSupport.TestDataAccess data, AuthPluginConfig config, EventBus events) {
        return new AuthServiceImpl(data, config, events);
    }

    /** 预置 BCrypt 存量用户（模拟 media 侧遗留，验证登录后升级 Argon2id）。 */
    static long seedBcryptUser(H2DataSupport.TestDataAccess data, String username, String password) {
        UserRow user = new UserRow();
        user.setUsername(username);
        user.setEmail(username + "@hermit.local");
        user.setDisplayName(username);
        user.setStatus("enabled");
        data.mapper(UserMapper.class).insertUser(user);
        String bcryptHash = Password.hash(password).with(BcryptFunction.getInstance(12)).getResult();
        data.mapper(UserCredentialMapper.class).insertCredential(user.getId(), "bcrypt", bcryptHash);
        data.mapper(UserRoleMapper.class).addRole(user.getId(), "user");
        return user.getId();
    }

    static void seedUser(H2DataSupport.TestDataAccess data, String username, String password, String role) {
        UserRow user = new UserRow();
        user.setUsername(username);
        user.setEmail(username + "@hermit.local");
        user.setDisplayName(username);
        user.setStatus("enabled");
        data.mapper(UserMapper.class).insertUser(user);
        data.mapper(UserCredentialMapper.class).insertCredential(user.getId(), PasswordHasher.currentAlgo(),
                PasswordHasher.hash(password));
        data.mapper(UserRoleMapper.class).addRole(user.getId(), role);
    }

    private static final class MapConfigService implements com.bb_docs.hermitix.server.api.spi.ConfigService {
        private final Map<String, String> settings;

        private MapConfigService(Map<String, String> settings) {
            this.settings = settings;
        }

        @Override
        public java.util.Optional<String> get(String pluginId, String key) {
            return java.util.Optional.ofNullable(settings.get(key));
        }

        @Override
        public String get(String pluginId, String key, String defaultValue) {
            return settings.getOrDefault(key, defaultValue);
        }

        @Override
        public Map<String, String> namespace(String pluginId) {
            return Map.copyOf(settings);
        }

        @Override
        public AutoCloseable onChange(String pluginId, Runnable listener) {
            return () -> {
            };
        }
    }

    /** DataAccess 关闭兜底（每个测试 @AfterEach 调）。 */
    static void close(DataAccess data) {
        if (data instanceof H2DataSupport.TestDataAccess test) {
            test.close();
        }
    }
}
