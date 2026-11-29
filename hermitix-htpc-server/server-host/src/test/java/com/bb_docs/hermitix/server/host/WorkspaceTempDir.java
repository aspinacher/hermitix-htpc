package com.bb_docs.hermitix.server.host;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.atomic.AtomicLong;

import org.junit.jupiter.api.extension.AnnotatedElementContext;
import org.junit.jupiter.api.extension.ExtensionContext;
import org.junit.jupiter.api.io.TempDirFactory;

/**
 * 测试临时目录工厂（2026-11-29 硬规则：全域禁写 C 盘临时目录）。
 *
 * <p>JUnit 默认 {@ code @TempDir} 走 {@code java.io.tmpdir}——本机指向 C 盘用户
 * 临时目录，违反「临时文件禁落 C 盘」硬规则。本工厂改落模块 {@code target/tmp}
 * （D 盘 workspace 内），解析序：{@code HERMITIX_TMPDIR} 环境变量 →
 * {@code <user.dir>/target/tmp/<测试类>-<nano>-<seq>}。
 */
public final class WorkspaceTempDir implements TempDirFactory {

    private static final AtomicLong SEQ = new AtomicLong();

    @Override
    public Path createTempDirectory(AnnotatedElementContext annotatedElementContext,
            ExtensionContext extensionContext) throws Exception {
        Path base = baseDir();
        String tag = extensionContext.getRequiredTestClass().getSimpleName();
        Path dir = base.resolve(tag + "-" + System.nanoTime() + "-" + SEQ.incrementAndGet());
        Files.createDirectories(dir);
        return dir;
    }

    private static Path baseDir() throws Exception {
        String override = System.getenv("HERMITIX_TMPDIR");
        if (override != null && !override.isBlank()) {
            return Path.of(override).toAbsolutePath().normalize();
        }
        return Path.of(System.getProperty("user.dir", ".")).toAbsolutePath()
                .resolve("target").resolve("tmp");
    }
}