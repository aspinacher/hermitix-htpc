package com.bb_docs.hermitix.server.db;

import static org.junit.jupiter.api.Assertions.*;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import com.bb_docs.hermitix.server.db.Packages.CatalogEntry;
import com.bb_docs.hermitix.server.db.Packages.ReleaseRow;

/// 包目录实库用例（T-E7-01）：H2（MySQL 模式）直测 ensure 幂等 / release 幂等 / 目录过滤 / 制品落盘校验。
class PackageCatalogH2Test {

    @TempDir
    static Path tmpDir;

    @BeforeAll
    static void initDb() {
        Db.init("jdbc:h2:mem:pktest;MODE=MySQL;DATABASE_TO_LOWER=TRUE;CASE_INSENSITIVE_IDENTIFIERS=TRUE", "sa", "", false);
        Db.inTx(s -> {
            Q.exec(s, "CREATE TABLE packages (id VARCHAR(36) PRIMARY KEY, name VARCHAR(128) NOT NULL, kind VARCHAR(32) NOT NULL, license VARCHAR(128) NOT NULL, publisher VARCHAR(128), homepage VARCHAR(512), created_at TIMESTAMP)");
            Q.exec(s, "CREATE TABLE package_releases (id VARCHAR(36) PRIMARY KEY, package_id VARCHAR(36) NOT NULL, version VARCHAR(64) NOT NULL, channel VARCHAR(16) NOT NULL DEFAULT 'stable', os VARCHAR(32) NOT NULL, arch VARCHAR(16) NOT NULL, format VARCHAR(16) NOT NULL, sha256 VARCHAR(64), size BIGINT, url VARCHAR(512), min_app_version VARCHAR(32), published_at TIMESTAMP)");
            return null;
        });
    }

    @Test
    void ensurePackageIdempotent() {
        Packages.PackageRow a = Packages.ensure("RetroArch", "emulator", "GPL-3.0", "libretro", "https://retroarch.com");
        Packages.PackageRow b = Packages.ensure("RetroArch", "emulator", "GPL-3.0", "libretro", "https://retroarch.com");
        assertEquals(a.id(), b.id(), "同名 ensure 应返回同一包");
        assertEquals("RetroArch", a.name());
    }

    @Test
    void ensureReleaseIdempotent() {
        var pkg = Packages.ensure("Mesen", "emulator", "GPL-3.0", null, null);
        ReleaseRow a = Packages.ensureRelease(pkg.id(), "1.0.0", "stable", "windows", "x64", "zip", null);
        ReleaseRow b = Packages.ensureRelease(pkg.id(), "1.0.0", "stable", "windows", "x64", "zip", null);
        assertEquals(a.id(), b.id(), "同键 ensureRelease 应返回同一 release");
        assertEquals("stable", a.channel());
    }

    @Test
    void catalogFiltersByOsArch() {
        var pkg = Packages.ensure("DuckStation", "emulator", "GPL-3.0", null, null);
        Packages.ensureRelease(pkg.id(), "1.0.0", "stable", "windows", "x64", "zip", null);
        List<CatalogEntry> win = Packages.catalog("windows", "x64", "stable");
        assertTrue(win.stream().anyMatch(e -> e.pkg().id().equals(pkg.id())));
        List<CatalogEntry> mac = Packages.catalog("macos", "arm64", "stable");
        assertTrue(mac.stream().noneMatch(e -> e.pkg().id().equals(pkg.id())), "异平台不应出现");
        // channel 空串 = 全部渠道
        List<CatalogEntry> all = Packages.catalog("windows", "x64", "");
        assertTrue(all.size() >= win.size());
    }

    @Test
    void storeSaveArtifactVerifiesSha256() throws Exception {
        PackageStore store = new PackageStore(tmpDir.resolve("pk").toString());
        byte[] data = "hello package".getBytes("UTF-8");
        // 正确 sha256（预计算）
        String good = PackageCatalogH2Test.sha256Hex(data);
        String actual = store.saveArtifact("p1", "1.0.0", "pkg.zip", data, good);
        assertEquals(good, actual);
        assertTrue(Files.exists(tmpDir.resolve("pk").resolve("p1").resolve("1.0.0").resolve("pkg.zip")));
        // 不匹配 → 400 语义（IllegalArgumentException）且不留文件
        // 不匹配 → 400 语义（IllegalArgumentException）且不留文件
        assertThrows(IllegalArgumentException.class, () -> {
            try {
                store.saveArtifact("p2", "1.0.0", "bad.zip", data, "deadbeef");
            } catch (IllegalArgumentException e) {
                throw e;
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        });
        assertFalse(Files.exists(tmpDir.resolve("pk").resolve("p2").resolve("1.0.0").resolve("bad.zip")));
    }

    @Test
    void storeRejectsPathTraversal() {
        PackageStore store = new PackageStore(tmpDir.resolve("pk2").toString());
        assertThrows(IllegalArgumentException.class, () -> {
            try {
                store.saveArtifact("p3", "1.0.0", "../evil.zip", "x".getBytes(), null);
            } catch (IllegalArgumentException e) {
                throw e;
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        });
    }

    static String sha256Hex(byte[] data) {
        try {
            java.security.MessageDigest md = java.security.MessageDigest.getInstance("SHA-256");
            StringBuilder sb = new StringBuilder();
            for (byte b : md.digest(data)) sb.append(String.format("%02x", b));
            return sb.toString();
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }
}
