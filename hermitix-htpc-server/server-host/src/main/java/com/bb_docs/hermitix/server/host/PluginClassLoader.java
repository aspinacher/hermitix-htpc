package com.bb_docs.hermitix.server.host;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Enumeration;
import java.util.List;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;

/**
 * 插件类加载器：子类优先加载插件自有类；api 与共享三方库走父加载器（类型一致，见 01 §5）。
 * 共享包前缀（parent-first）：server-api、netty、jackson、slf4j/logback、yaml。
 */
public final class PluginClassLoader extends URLClassLoader {

    private static final List<String> PARENT_FIRST = List.of(
            "com.bb_docs.hermitix.server.api.",
            "io.netty.",
            "com.fasterxml.jackson.",
            "org.slf4j.",
            "ch.qos.logback.",
            "org.yaml.",
            "com.zaxxer.",
            "org.apache.ibatis.",
            "org.flywaydb.",
            "com.mysql.",
            "redis.clients.",
            "software.amazon.awssdk.",
            "org.jmdns.",
            "io.jsonwebtoken.",
            "com.password4j.");

    static {
        registerAsParallelCapable();
    }

    public PluginClassLoader(Path pluginJar, ClassLoader parent) throws IOException {
        super(new URL[]{pluginJar.toUri().toURL()}, parent);
    }

    public PluginClassLoader(Path pluginDir, boolean exploded, ClassLoader parent) throws IOException {
        super(new URL[]{pluginDir.toUri().toURL()}, parent);
    }

    @Override
    protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
        synchronized (getClassLoadingLock(name)) {
            Class<?> loaded = findLoadedClass(name);
            if (loaded == null) {
                if (isParentFirst(name)) {
                    loaded = super.loadClass(name, resolve);
                } else {
                    try {
                        loaded = findClass(name);
                    } catch (ClassNotFoundException e) {
                        loaded = super.loadClass(name, resolve);
                    }
                }
            }
            if (resolve) {
                resolveClass(loaded);
            }
            return loaded;
        }
    }

    private static boolean isParentFirst(String name) {
        for (String prefix : PARENT_FIRST) {
            if (name.startsWith(prefix)) {
                return true;
            }
        }
        return false;
    }

    /** 读 jar 内 MANIFEST.MF 属性（描述符来源）。 */
    public static java.util.jar.Attributes readManifest(Path jar) throws IOException {
        try (JarFile jf = new JarFile(jar.toFile())) {
            return jf.getManifest().getMainAttributes();
        }
    }

    /** 工具：classpath 上读资源（测试与 DEBUG 用）。 */
    public static byte[] readAll(Path file) throws IOException {
        try (InputStream in = Files.newInputStream(file); ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            in.transferTo(out);
            return out.toByteArray();
        }
    }

    /** 工具：jar 内是否存在某条目（开发期断言）。 */
    public static boolean hasEntry(Path jar, String entry) throws IOException {
        try (JarFile jf = new JarFile(jar.toFile())) {
            return jf.getEntry(entry) != null;
        }
    }
}
