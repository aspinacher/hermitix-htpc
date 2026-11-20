package com.bb_docs.hermitix.config;

import com.bb_docs.hermitix.server.api.spi.ConfigService;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.yaml.snakeyaml.Yaml;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArraySet;
import java.util.function.Function;

/**
 * CP-2 config-plugin 的内存 ConfigService 实现（FP-C21 ~ FP-C23）。
 *
 * <p>加载分层（doc 03 CP-2 + doc 04）：
 * <ul>
 *   <li>基线：application.yml 经 snakeyaml 解析后扁平化为点号键（嵌套 map 递归、list 逗号连接、null → 空串）；
 *       顶层只应有 {@code server:}（宿主）与 {@code plugins:}（插件命名空间）两棵子树；</li>
 *   <li>覆盖：环境变量优先。键名转换 = 点/横线 → 下划线大写（{@code db.url→DB_URL}、
 *       {@code s3.public-endpoint→S3_PUBLIC_ENDPOINT}）。全名（含分层前缀，如
 *       {@code PLUGINS_MEDIA_DB_URL}）优先，命名空间内短名（{@code DB_URL}）回退；</li>
 *   <li>越界保护：{@code get(pluginId, key)} 只允许读 {@code plugins.<pluginId>.*} 与
 *       {@code server.*}，其他插件命名空间抛 {@link IllegalStateException}；</li>
 *   <li>无 DB：内存实现；变更经 {@link #set}/{@link #setAll}/{@link #remove}/{@link #reload}
 *       落到基线后按命名空间分发监听（doc 01 §6：ConfigChanged 按插件分发，server.* 广播）。</li>
 * </ul>
 *
 * <p>线程安全：基线 map 读写均在 {@code synchronized(this)} 内；监听器用
 * CopyOnWriteArraySet（并发注册/注销/触发安全），close 幂等。
 */
public final class YamlConfigService implements ConfigService {

    private static final Logger log = LoggerFactory.getLogger(YamlConfigService.class);

    static final String SERVER_PREFIX = "server.";
    static final String PLUGINS_PREFIX = "plugins.";

    /**
     * 环境变量名转换：点/横线 → 下划线大写。
     * 例：db.url→DB_URL；s3.public-endpoint→S3_PUBLIC_ENDPOINT；
     * server.port→SERVER_PORT；plugins.media.s3.public-endpoint→PLUGINS_MEDIA_S3_PUBLIC_ENDPOINT。
     */
    public static String toEnvName(String key) {
        Objects.requireNonNull(key, "key");
        StringBuilder sb = new StringBuilder(key.length() + 8);
        for (int i = 0; i < key.length(); i++) {
            char c = key.charAt(i);
            if (c == '.' || c == '-') {
                sb.append('_');
            } else {
                sb.append(Character.toUpperCase(c));
            }
        }
        return sb.toString();
    }

    private final Map<String, String> values;                 // 扁平基线（含运行期变更）
    private final Function<String, String> env;               // 环境变量查询（默认 System::getenv，测试可注入）
    private final List<String> requiredKeys;                  // FP-C21 快速失败清单
    private final Map<String, CopyOnWriteArraySet<Runnable>> listeners = new ConcurrentHashMap<>();

    private YamlConfigService(Map<String, String> values, Function<String, String> env, Collection<String> requiredKeys) {
        this.values = new LinkedHashMap<>(values);
        this.env = (env == null ? System::getenv : env);
        this.requiredKeys = List.copyOf(requiredKeys == null ? List.of() : requiredKeys);
    }

    /** 空基线 + 真实环境变量（无配置文件场景）。 */
    public static YamlConfigService empty() {
        return new YamlConfigService(Map.of(), System::getenv, List.of());
    }

    /** 深拷贝当前值（reload/缓存用）。 */
    public static YamlConfigService copyOf(Map<String, String> values, Function<String, String> env) {
        return new YamlConfigService(values, env, List.of());
    }

    /**
     * 加载 application.yml 并构造服务。
     *
     * @param file         yml 路径；不存在 = 空基线 + WARN（不致命，容器可纯 env 驱动）
     * @param env          环境变量查询函数；null = System::getenv
     * @param requiredKeys 必填键清单；缺项（yml 与 env 均无）抛 IllegalStateException（快速失败）
     */
    public static YamlConfigService load(Path file, Function<String, String> env, Collection<String> requiredKeys) {
        Map<String, String> flat = new LinkedHashMap<>();
        if (file != null && Files.isRegularFile(file)) {
            try (InputStream in = Files.newInputStream(file)) {
                Object root = new Yaml().load(in);
                if (root != null) {
                    if (!(root instanceof Map)) {
                        throw new IllegalStateException("application.yml root must be a mapping: " + file);
                    }
                    @SuppressWarnings("unchecked")
                    Map<String, Object> map = (Map<String, Object>) root;
                    flatten("", map, flat);
                }
            } catch (IOException e) {
                throw new IllegalStateException("cannot read application.yml: " + file, e);
            }
            log.info("config loaded from {}: {} keys", file, flat.size());
        } else {
            log.warn("application.yml not found at {}, starting with empty baseline", file);
        }
        YamlConfigService svc = new YamlConfigService(flat, env, requiredKeys);
        svc.checkRequired(file);
        return svc;
    }

    /** 重新加载 yml（替换基线）+ 重新执行必填校验；按广播通知全部监听。 */
    public synchronized void reload(Path file) {
        Map<String, String> flat = new LinkedHashMap<>();
        if (file != null && Files.isRegularFile(file)) {
            try (InputStream in = Files.newInputStream(file)) {
                Object root = new Yaml().load(in);
                if (root != null) {
                    if (!(root instanceof Map)) {
                        throw new IllegalStateException("application.yml root must be a mapping: " + file);
                    }
                    @SuppressWarnings("unchecked")
                    Map<String, Object> map = (Map<String, Object>) root;
                    flatten("", map, flat);
                }
            } catch (IOException e) {
                throw new UncheckedIOException("cannot read application.yml: " + file, e);
            }
        } else {
            log.warn("application.yml not found at {}, reload cleared baseline", file);
        }
        values.clear();
        values.putAll(flat);
        checkRequired(file);
        log.info("config reloaded from {}: {} keys", file, flat.size());
        fireAll();
    }

    private void checkRequired(Path file) {
        List<String> missing = new ArrayList<>();
        for (String key : requiredKeys) {
            if (!values.containsKey(key) && envValue(key) == null) {
                missing.add(key);
            }
        }
        if (!missing.isEmpty()) {
            throw new IllegalStateException(
                    "missing required config keys " + missing + (file == null ? "" : " in " + file)
                            + " (FP-C21 fail fast: set the key in application.yml or its env override)");
        }
    }

    private static void flatten(String prefix, Map<String, Object> src, Map<String, String> out) {
        for (Map.Entry<String, Object> e : src.entrySet()) {
            String key = prefix.isEmpty() ? String.valueOf(e.getKey()) : prefix + "." + e.getKey();
            Object v = e.getValue();
            if (v instanceof Map<?, ?> nested) {
                @SuppressWarnings("unchecked")
                Map<String, Object> m = (Map<String, Object>) nested;
                flatten(key, m, out);
            } else if (v == null) {
                out.put(key, "");
            } else if (v instanceof List<?> list) {
                StringBuilder joined = new StringBuilder();
                for (Object item : list) {
                    if (!joined.isEmpty()) {
                        joined.append(",");
                    }
                    joined.append(item);
                }
                out.put(key, joined.toString());
            } else {
                out.put(key, v.toString());
            }
        }
    }

    // ---------------- ConfigService SPI ----------------

    @Override
    public Optional<String> get(String pluginId, String key) {
        String full = resolve(pluginId, key);
        String env = envValue(full);
        if (env != null) {
            return Optional.of(env);
        }
        synchronized (this) {
            return Optional.ofNullable(values.get(full));
        }
    }

    @Override
    public String get(String pluginId, String key, String defaultValue) {
        return get(pluginId, key).orElse(defaultValue);
    }

    @Override
    public Map<String, String> namespace(String pluginId) {
        if (pluginId == null || pluginId.isBlank()) {
            throw new IllegalArgumentException("pluginId must not be blank");
        }
        String prefix = PLUGINS_PREFIX + pluginId + ".";
        Map<String, String> view = new LinkedHashMap<>();
        List<String> keys;
        synchronized (this) {
            keys = new ArrayList<>(values.keySet());
        }
        for (String key : keys) {
            if (key.startsWith(prefix)) {
                String env = envValue(key);
                synchronized (this) {
                    view.put(key.substring(prefix.length()), env != null ? env : values.get(key));
                }
            }
        }
        return Collections.unmodifiableMap(view);
    }

    @Override
    public AutoCloseable onChange(String pluginId, Runnable listener) throws Exception {
        Objects.requireNonNull(pluginId, "pluginId");
        Objects.requireNonNull(listener, "listener");
        CopyOnWriteArraySet<Runnable> set = listeners.computeIfAbsent(pluginId, k -> new CopyOnWriteArraySet<>());
        set.add(listener);
        return () -> set.remove(listener);
    }

    // ---------------- 运行期变更（宿主/调试通道；触发按插件分发） ----------------

    /** 写入基线值并通知归属监听；返回旧值。key 须为完整扁平键（server.* 或 plugins.<id>.*）。 */
    public synchronized String set(String key, String value) {
        Objects.requireNonNull(key, "key");
        String old = values.put(key, value);
        notifyFor(key);
        return old;
    }

    /** 批量写入；逐键通知。 */
    public synchronized void setAll(Map<String, String> overrides) {
        for (Map.Entry<String, String> e : overrides.entrySet()) {
            values.put(e.getKey(), e.getValue());
            notifyFor(e.getKey());
        }
    }

    /** 删除并通知；返回旧值。 */
    public synchronized String remove(String key) {
        String old = values.remove(key);
        notifyFor(key);
        return old;
    }

    /** 当前基线快照（不可变视图）。 */
    public synchronized Map<String, String> snapshot() {
        return Collections.unmodifiableMap(new LinkedHashMap<>(values));
    }

    public List<String> requiredKeys() {
        return Collections.unmodifiableList(requiredKeys);
    }

    // ---------------- 内部 ----------------

    /**
     * 解析调用方键为完整扁平键；越界（其他插件命名空间）抛 IllegalStateException。
     * 允许形态：{@code server.*}（宿主公共）、{@code plugins.<pluginId>.*}（自身全键）、
     * 其余相对键（自动归属 {@code plugins.<pluginId>.<key>}）。
     */
    static String resolve(String pluginId, String key) {
        if (pluginId == null || pluginId.isBlank()) {
            throw new IllegalArgumentException("pluginId must not be blank");
        }
        if (key == null || key.isBlank()) {
            throw new IllegalArgumentException("key must not be blank");
        }
        if (key.startsWith(SERVER_PREFIX)) {
            return key;
        }
        if (key.startsWith(PLUGINS_PREFIX)) {
            String mine = PLUGINS_PREFIX + pluginId + ".";
            if (!key.startsWith(mine)) {
                throw new IllegalStateException(
                        "plugin '" + pluginId + "' may not read config key outside its namespace: " + key);
            }
            return key;
        }
        return PLUGINS_PREFIX + pluginId + "." + key;
    }

    /** 环境变量覆盖：全名优先，server.* 与自有插件命名空间内短名回退。 */
    private String envValue(String fullKey) {
        String v = env.apply(toEnvName(fullKey));
        if (v != null) {
            return v;
        }
        if (fullKey.startsWith(SERVER_PREFIX)) {
            v = env.apply(toEnvName(fullKey.substring(SERVER_PREFIX.length())));
        } else if (fullKey.startsWith(PLUGINS_PREFIX)) {
            String suffix = shortSuffix(fullKey);
            if (suffix != null) {
                v = env.apply(toEnvName(suffix));
            }
        }
        return v;
    }

    /** plugins.<id>.<rest...> → <rest...>；无 id 段或缺后缀返回 null。 */
    static String shortSuffix(String fullKey) {
        if (!fullKey.startsWith(PLUGINS_PREFIX)) {
            return null;
        }
        int firstDot = fullKey.indexOf('.', PLUGINS_PREFIX.length());
        if (firstDot < 0 || firstDot == fullKey.length() - 1) {
            return null;
        }
        return fullKey.substring(firstDot + 1);
    }

    private void notifyFor(String key) {
        if (key.startsWith(PLUGINS_PREFIX)) {
            int second = key.indexOf('.', PLUGINS_PREFIX.length());
            if (second > PLUGINS_PREFIX.length()) {
                fire(key.substring(PLUGINS_PREFIX.length(), second));
                return;
            }
        }
        fireAll();
    }

    private void fireAll() {
        for (String pluginId : List.copyOf(listeners.keySet())) {
            fire(pluginId);
        }
    }

    private void fire(String pluginId) {
        Set<Runnable> set = listeners.get(pluginId);
        if (set == null || set.isEmpty()) {
            return;
        }
        for (Runnable r : set) {
            try {
                r.run();
            } catch (RuntimeException ex) {
                log.warn("config listener failed for plugin {}", pluginId, ex);
            }
        }
    }
}
