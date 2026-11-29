package com.bb_docs.hermitix.server.host;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.jupiter.api.Assertions.*;

/** 06 §3 隔离抽测：子类优先生效；api 类型父加载（类型一致）。 */
class PluginClassLoaderIsolationTest {

    private void copyClass(Path dir, String className) throws Exception {
        String rel = className.replace('.', '/') + ".class";
        Path target = dir.resolve(rel);
        Files.createDirectories(target.getParent());
        try (var in = getClass().getClassLoader().getResourceAsStream(rel); OutputStream out = Files.newOutputStream(target)) {
            assertNotNull(in);
            in.transferTo(out);
        }
    }

    @Test
    void childFirstLoadsOwnCopyAndFallsBackToParent(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        Path a = tmp.resolve("a");
        Path b = tmp.resolve("b");
        Files.createDirectories(a);
        Files.createDirectories(b);
        String fqcn = "com.bb_docs.hermitix.server.host.testplugin.Isolation";
        copyClass(a, fqcn); // 仅 A 目录带该类

        PluginClassLoader la = new PluginClassLoader(a, true, getClass().getClassLoader());
        PluginClassLoader lb = new PluginClassLoader(b, true, getClass().getClassLoader());

        Class<?> fromA = la.loadClass(fqcn);
        Class<?> fromB = lb.loadClass(fqcn);
        Class<?> fromParent = getClass().getClassLoader().loadClass(fqcn);

        assertNotSame(fromParent, fromA, "A 目录命中：子类优先，加载自己的副本");
        assertSame(fromParent, fromB, "B 目录未命中：回落父加载器");
        assertNotSame(fromA, fromB, "A 与父加载是不同 Class 实例");
    }

    @Test
    void apiTypesAreSharedViaParent(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        Files.createDirectories(tmp);
        PluginClassLoader loader = new PluginClassLoader(tmp, true, getClass().getClassLoader());
        Class<?> pluginType = loader.loadClass("com.bb_docs.hermitix.server.api.plugin.Plugin");
        assertSame(com.bb_docs.hermitix.server.api.plugin.Plugin.class, pluginType,
                "api/SPI 必须由父加载器加载，保证插件间类型一致");
    }

    @Test
    void twoPluginsWithSameClassAreIsolated(@TempDir(factory = WorkspaceTempDir.class) Path tmp) throws Exception {
        Path a = tmp.resolve("a");
        Path b = tmp.resolve("b");
        Files.createDirectories(a);
        Files.createDirectories(b);
        String fqcn = "com.bb_docs.hermitix.server.host.testplugin.Isolation";
        copyClass(a, fqcn);
        copyClass(b, fqcn);
        PluginClassLoader la = new PluginClassLoader(a, true, getClass().getClassLoader());
        PluginClassLoader lb = new PluginClassLoader(b, true, getClass().getClassLoader());
        assertNotSame(la.loadClass(fqcn), lb.loadClass(fqcn), "两插件同名类互不冲突");
    }
}
