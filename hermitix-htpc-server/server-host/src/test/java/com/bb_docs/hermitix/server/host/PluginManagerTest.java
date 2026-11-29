package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.host.testplugin.TestPluginA;
import com.bb_docs.hermitix.server.host.testplugin.TestPluginB;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.jar.Attributes;
import java.util.jar.Manifest;

import static org.junit.jupiter.api.Assertions.*;

/** P0-03 验收：扫描/描述符/依赖校验/拓扑/生命周期/隔离。 */
class PluginManagerTest {

    /** 把测试插件的 class 字节复制进 exploded 插件目录（目录名与插件 id 可不同，用于重复 id 测试）。 */
    private void writeExploded(Path pluginsDir, String dirName, String id, String className, String deps, String platformVersion) throws Exception {
        Path dir = pluginsDir.resolve(dirName);
        Path classes = dir.resolve("classes");
        Files.createDirectories(classes);
        String rel = className.replace('.', '/') + ".class";
        Path target = classes.resolve(rel);
        Files.createDirectories(target.getParent());
        try (var in = getClass().getClassLoader().getResourceAsStream(rel); OutputStream out = Files.newOutputStream(target)) {
            assertNotNull(in, "测试类字节应存在于 classpath: " + rel);
            in.transferTo(out);
        }
        Manifest manifest = new Manifest();
        Attributes attrs = manifest.getMainAttributes();
        attrs.put(Attributes.Name.MANIFEST_VERSION, "1.0");
        attrs.putValue("Plugin-Id", id);
        attrs.putValue("Plugin-Class", className);
        attrs.putValue("Plugin-Version", "1.0.0");
        attrs.putValue("Plugin-Dependencies", deps);
        attrs.putValue("Plugin-Platform-Version", platformVersion);
        try (OutputStream out = Files.newOutputStream(dir.resolve("plugin.properties"))) {
            manifest.write(out);
        }
    }

    @Test
    void registeredRoutesAttributedToPlugin(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        writeExploded(tmp, "a-plugin", "a-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginA", "", "1.0.0");
        PluginManager manager = new PluginManager(tmp, new ServiceRegistry());
        manager.load();
        com.bb_docs.hermitix.server.host.http.RouterImpl router = new com.bb_docs.hermitix.server.host.http.RouterImpl();
        manager.startAll(router, new InMemoryEventBus(), null);
        Map<String, String> index = router.routeIndex();
        assertTrue(index.containsKey("GET /api/test/a"), "测试插件应登记路由");
        assertEquals("a-plugin", index.get("GET /api/test/a"), "路由归属应为插件 id 而非 host");
    }

    @Test
    void loadsTwoPluginsInDependencyOrder(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        writeExploded(tmp, "a-plugin", "a-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginA", "", "1.0.0");
        writeExploded(tmp, "b-plugin", "b-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginB", "a-plugin@1.0.0", "1.0.0");
        PluginManager manager = new PluginManager(tmp, new ServiceRegistry());
        manager.load();
        assertEquals(List.of("a-plugin", "b-plugin"), manager.ids());
        manager.startAll(new com.bb_docs.hermitix.server.host.http.RouterImpl(), new InMemoryEventBus(), null);
        assertTrue(TestPluginA.STARTED, "a 插件应已启动");
        assertTrue(TestPluginB.STARTED, "b 插件应已启动（拓扑序在 a 之后）");
        manager.stopAll();
        assertFalse(TestPluginA.STARTED);
        assertFalse(TestPluginB.STARTED);
    }

    @Test
    void duplicateIdRejected(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        writeExploded(tmp, "a-plugin", "a-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginA", "", "1.0.0");
        writeExploded(tmp, "clone-dir", "a-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginB", "", "1.0.0");
        PluginManager manager = new PluginManager(tmp, new ServiceRegistry());
        IllegalStateException e = assertThrows(IllegalStateException.class, manager::load);
        assertTrue(e.getMessage().contains("重复"));
    }

    @Test
    void missingDependencyRejected(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        writeExploded(tmp, "b-plugin", "b-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginB", "a-plugin@1.0.0", "1.0.0");
        PluginManager manager = new PluginManager(tmp, new ServiceRegistry());
        IllegalStateException e = assertThrows(IllegalStateException.class, manager::load);
        assertTrue(e.getMessage().contains("依赖缺失"));
    }

    @Test
    void cyclicDependencyRejected(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        writeExploded(tmp, "a-plugin", "a-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginA", "b-plugin@1.0.0", "1.0.0");
        writeExploded(tmp, "b-plugin", "b-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginB", "a-plugin@1.0.0", "1.0.0");
        PluginManager manager = new PluginManager(tmp, new ServiceRegistry());
        IllegalStateException e = assertThrows(IllegalStateException.class, manager::load);
        assertTrue(e.getMessage().contains("循环"));
    }

    @Test
    void incompatiblePlatformVersionRejected(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        writeExploded(tmp, "a-plugin", "a-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginA", "", "2.0.0");
        PluginManager manager = new PluginManager(tmp, new ServiceRegistry());
        IllegalStateException e = assertThrows(IllegalStateException.class, manager::load);
        assertTrue(e.getMessage().contains("平台版本"));
    }

    @Test
    void singlePluginStartFailureDoesNotBlockOthers(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        // 指向一个不存在的插件类：start 失败标记 FAILED，宿主继续
        Path dir = tmp.resolve("bad-plugin");
        Files.createDirectories(dir);
        Manifest manifest = new Manifest();
        Attributes attrs = manifest.getMainAttributes();
        attrs.put(Attributes.Name.MANIFEST_VERSION, "1.0");
        attrs.putValue("Plugin-Id", "bad-plugin");
        attrs.putValue("Plugin-Class", "com.bb_docs.hermitix.server.host.NoSuchPlugin");
        attrs.putValue("Plugin-Version", "1.0.0");
        attrs.putValue("Plugin-Platform-Version", "1.0.0");
        try (OutputStream out = Files.newOutputStream(dir.resolve("plugin.properties"))) {
            manifest.write(out);
        }
        writeExploded(tmp, "a-plugin", "a-plugin", "com.bb_docs.hermitix.server.host.testplugin.TestPluginA", "", "1.0.0");
        PluginManager manager = new PluginManager(tmp, new ServiceRegistry());
        manager.load();
        manager.startAll(new com.bb_docs.hermitix.server.host.http.RouterImpl(), new InMemoryEventBus(), null);
        assertEquals(PluginState.FAILED, manager.plugins().stream()
                .filter(p -> p.descriptor().id().equals("bad-plugin")).findFirst().orElseThrow().state());
        assertTrue(TestPluginA.STARTED, "好插件不受坏插件影响");
    }
}
