package com.bb_docs.hermitix.server.db;

import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;

/// 包制品本地磁盘存储（T-E7-01；对象存储 T-E7-02 非目标）。
/// 布局 {packagesDir}/{packageId}/{version}/{filename}；上传先落临时文件、SHA-256 校验通过后原子改名。
public final class PackageStore {
    private final Path root;

    public PackageStore(String packagesDir) {
        this.root = Path.of(packagesDir == null || packagesDir.isBlank() ? "./data/packages" : packagesDir);
    }

    public Path root() { return root; }

    /// 校验 + 落盘；返回实际 sha256（hex 小写）。校验失败抛 IllegalArgumentException（路由层转 400）。
    public String saveArtifact(String packageId, String version, String filename, byte[] bytes, String expectedSha256) throws Exception {
        if (filename == null || filename.isBlank() || filename.contains("..") || filename.contains("/") || filename.contains("\\\\")) {
            throw new IllegalArgumentException("filename must be a bare file name");
        }
        MessageDigest md = MessageDigest.getInstance("SHA-256");
        byte[] digest = md.digest(bytes);
        var sb = new StringBuilder();
        for (byte b : digest) sb.append(String.format("%02x", b));
        String actual = sb.toString();
        if (expectedSha256 != null && !expectedSha256.isBlank() && !actual.equalsIgnoreCase(expectedSha256.trim())) {
            throw new IllegalArgumentException("sha256 mismatch: expected " + expectedSha256 + " actual " + actual);
        }
        Path dir = root.resolve(packageId).resolve(version);
        Files.createDirectories(dir);
        Path tmp = dir.resolve(filename + ".uploading");
        Path dst = dir.resolve(filename);
        Files.write(tmp, bytes);
        Files.move(tmp, dst, StandardCopyOption.REPLACE_EXISTING);
        return actual;
    }

    /// 读取制品（MVP 全量入内存；包体量级为模拟器安装包，可接受）。
    public byte[] readArtifact(String packageId, String version, String filename) throws Exception {
        return Files.readAllBytes(root.resolve(packageId).resolve(version).resolve(filename));
    }

    /// 由 release 的 url（/{packageId}/{version}/{filename}）解析磁盘路径。
    public Path resolve(String url) {
        return root.resolve(url.replaceFirst("^/", ""));
    }

    /// 整文件读取（MVP 全量入内存）。
    public byte[] readAll(Path p) throws Exception {
        return Files.readAllBytes(p);
    }

    /// delete artifact dir cleanup (called by package cascade delete)
    public void deleteArtifact(String url) throws Exception {
        // url = /{packageId}/{version}/{filename} -> remove package dir
        String pid = url.split("/")[1];
        java.nio.file.Path pkgDir = root.resolve(pid);
        if (java.nio.file.Files.exists(pkgDir)) {
            java.nio.file.Files.walk(pkgDir)
                    .sorted(java.util.Comparator.reverseOrder())
                    .forEach(p -> { try { java.nio.file.Files.deleteIfExists(p); } catch (Exception ignored) { } });
        }
    }
}
