package com.bb_docs.hermitix.server.web;

import com.bb_docs.hermitix.server.config.Config;
import com.bb_docs.hermitix.server.db.PackageStore;
import com.bb_docs.hermitix.server.db.Packages;
import com.bb_docs.hermitix.server.http.ApiException;
import com.bb_docs.hermitix.server.http.Ctx;
import com.bb_docs.hermitix.server.http.Json;
import com.bb_docs.hermitix.server.db.Db;
import com.bb_docs.hermitix.server.db.Q;
import java.util.List;
import java.util.Map;

/// 包目录端点（T-E7-01/03）：公开目录+下载（登录用户）、管理员发布（幂等）。
/// 制品存储为服务端本地磁盘（T-E7-02 对象存储为非目标）。
public final class PackageRoutes {
    private static volatile PackageStore store;

    private PackageRoutes() {}

    public static void init(Config cfg) {
        store = new PackageStore(cfg.packagesDir());
    }

    private static PackageStore store() {
        if (store == null) store = new PackageStore("./data/packages");
        return store;
    }

    // ===== 公开（登录用户）=====

    /// GET /api/catalog/packages?os=&arch=&channel= —— 真实目录（T-E7-04 客户端按本机平台过滤）。
    public static void catalog(Ctx ctx) {
        String os = ctx.query("os", "");
        String arch = ctx.query("arch", "");
        String channel = ctx.query("channel", "stable");
        if (os.isBlank() || arch.isBlank()) throw ApiException.validation("os and arch are required");
        var entries = Packages.catalog(os, arch, channel);
        var pkgs = new java.util.ArrayList<Map<String, Object>>();
        var rels = new java.util.ArrayList<Map<String, Object>>();
        for (var e : entries) {
            pkgs.add(Map.of("id", e.pkg().id(), "name", e.pkg().name(), "kind", e.pkg().kind(),
                    "license", e.pkg().license(),
                    "publisher", e.pkg().publisher() == null ? "" : e.pkg().publisher(),
                    "homepage", e.pkg().homepage() == null ? "" : e.pkg().homepage()));
            var m = new java.util.LinkedHashMap<String, Object>();
            m.put("id", e.release().id());
            m.put("packageId", e.release().packageId());
            m.put("version", e.release().version());
            m.put("channel", e.release().channel());
            m.put("os", e.release().os());
            m.put("arch", e.release().arch());
            m.put("format", e.release().format());
            m.put("sha256", e.release().sha256());
            m.put("size", e.release().size());
            m.put("url", "/api/catalog/download/" + e.release().id());
            m.put("minAppVersion", e.release().minAppVersion());
            m.put("publishedAt", e.release().publishedAt());
            rels.add(m);
        }
        ctx.json(200, Map.of("packages", pkgs, "releases", rels));
    }

    /// GET /api/catalog/download/{releaseId} —— 流式下载（ETag=sha256）。
    public static void download(Ctx ctx) {
        var rel = Packages.findRelease(ctx.param("releaseId"));
        if (rel == null || rel.url().isBlank()) throw ApiException.notFound("release or artifact not found");
        byte[] data;
        try {
            data = store().readAll(store().resolve(rel.url()));
        } catch (Exception e) {
            throw ApiException.notFound("artifact file missing: " + e.getMessage());
        }
        // HTTP Range 断点续传（RFC 9110 §14；对标 GitHub Releases/Maven Central）：bytes=start-end（end 可省）
        String range = ctx.header("Range");
        if (range != null && range.startsWith("bytes=")) {
            java.util.regex.Matcher m = java.util.regex.Pattern.compile("bytes=(\\d+)-(\\d*)").matcher(range);
            if (m.matches()) {
                long start = Long.parseLong(m.group(1));
                long end = m.group(2).isBlank() ? data.length - 1 : Long.parseLong(m.group(2));
                if (start >= data.length || end < start) {
                    throw ApiException.validation("range not satisfiable (file " + data.length + " bytes)");
                }
                end = Math.min(end, data.length - 1);
                byte[] slice = java.util.Arrays.copyOfRange(data, (int) start, (int) end + 1);
                ctx.binary(206, slice, "application/octet-stream",
                        Map.of("Content-Range", "bytes " + start + "-" + end + "/" + data.length));
                return;
            }
        }
        ctx.binary(200, data, "application/octet-stream");
    }

    // ===== 管理员（T-E7-03 发布链路）=====

    public record PackageBody(String name, String kind, String license, String publisher, String homepage) {}
    public record ReleaseBody(String version, String channel, String os, String arch, String format, String minAppVersion) {}

    /// POST /api/admin/packages —— 按 name 幂等 ensure。
    public static void ensurePackage(Ctx ctx) {
        requireAdmin(ctx);
        var b = Json.read(ctx.body, PackageBody.class);
        if (b.name() == null || b.name().isBlank()) throw ApiException.validation("name must not be blank");
        var row = Packages.ensure(b.name().trim(), b.kind() == null ? "emulator" : b.kind(),
                b.license() == null ? "" : b.license(), b.publisher(), b.homepage());
        ctx.json(200, pkgJson(row));
    }

    /// GET /api/admin/packages —— 全量包 + 发布。
    public static void listPackages(Ctx ctx) {
        requireAdmin(ctx);
        var all = Packages.listAll();
        var out = new java.util.ArrayList<Map<String, Object>>();
        for (var p : all) {
            var m = new java.util.LinkedHashMap<String, Object>(pkgJson(p));
            var rels = new java.util.ArrayList<Map<String, Object>>();
            Db.inTx(s -> {
                var rows = Q.list(s,
                    "SELECT id, package_id, version, channel, os, arch, format, sha256, size, url, min_app_version, published_at" +
                    " FROM package_releases WHERE package_id = ? ORDER BY published_at DESC", p.id());
                for (var r : rows) {
                    var rm = new java.util.LinkedHashMap<String, Object>();
                    for (var k : r.keySet()) {
                        Object v = r.get(k);
                        rm.put(k, v == null ? null : String.valueOf(v));
                    }
                    rels.add(rm);
                }
                return null;
            });
            m.put("releases", rels);
            out.add(m);
        }
        ctx.json(200, Map.of("packages", out));
    }

    /// POST /api/admin/packages/{id}/releases —— 同键幂等。
    public static void createRelease(Ctx ctx) {
        requireAdmin(ctx);
        var pkg = Packages.findPackage(ctx.param("id"));
        if (pkg == null) throw ApiException.notFound("package not found");
        var b = Json.read(ctx.body, ReleaseBody.class);
        if (b.version() == null || b.version().isBlank()) throw ApiException.validation("version must not be blank");
        var row = Packages.ensureRelease(pkg.id(), b.version().trim(),
                b.channel() == null || b.channel().isBlank() ? "stable" : b.channel().trim(),
                b.os() == null ? "" : b.os(), b.arch() == null ? "" : b.arch(),
                b.format() == null || b.format().isBlank() ? "zip" : b.format(), b.minAppVersion());
        ctx.json(200, relJson(row));
    }

    /// PUT /api/admin/packages/releases/{releaseId}/artifact?sha256=&filename= —— raw body 上传（D2）。
    public static void uploadArtifact(Ctx ctx) {
        requireAdmin(ctx);
        var rel = Packages.findRelease(ctx.param("releaseId"));
        if (rel == null) throw ApiException.notFound("release not found");
        if (ctx.bodyBytes == null || ctx.bodyBytes.length == 0) throw ApiException.validation("empty artifact body");
        String filename = ctx.query("filename", "");
        String expected = ctx.query("sha256", "");
        if (ctx.bodyBytes == null || ctx.bodyBytes.length == 0) throw ApiException.validation("empty artifact body");
        byte[] bytes = ctx.bodyBytes;
        String actual;
        try {
            actual = store().saveArtifact(rel.packageId(), rel.version(), filename, bytes, expected);
        } catch (IllegalArgumentException e) {
            throw ApiException.validation(e.getMessage());
        } catch (Exception e) {
            throw new RuntimeException("artifact save failed: " + e.getMessage(), e);
        }
        Packages.updateArtifact(rel.id(), actual, bytes.length, "/" + rel.packageId() + "/" + rel.version() + "/" + filename);
        ctx.json(200, Map.of("id", rel.id(), "sha256", actual, "size", bytes.length,
                "url", "/api/catalog/download/" + rel.id()));
    }

    private static void requireAdmin(Ctx ctx) {
        String userId = ctx.attr("userId", String.class);
        var user = com.bb_docs.hermitix.server.db.Users.findById(userId);
        if (user == null || !"admin".equals(user.role())) throw ApiException.forbidden();
    }

    private static Map<String, Object> pkgJson(Packages.PackageRow p) {
        var m = new java.util.LinkedHashMap<String, Object>();
        m.put("id", p.id());
        m.put("name", p.name());
        m.put("kind", p.kind());
        m.put("license", p.license());
        m.put("publisher", p.publisher());
        m.put("homepage", p.homepage());
        return m;
    }

    private static Map<String, Object> relJson(Packages.ReleaseRow r) {
        var m = new java.util.LinkedHashMap<String, Object>();
        m.put("id", r.id());
        m.put("packageId", r.packageId());
        m.put("version", r.version());
        m.put("channel", r.channel());
        m.put("os", r.os());
        m.put("arch", r.arch());
        m.put("format", r.format());
        m.put("sha256", r.sha256());
        m.put("size", r.size());
        m.put("url", r.url().isBlank() ? null : r.url());
        m.put("minAppVersion", r.minAppVersion());
        return m;
    }
    /// DELETE /api/admin/packages/{id} - cascade releases + artifact dir
    public static void deletePackage(Ctx ctx) {
        String id = ctx.param("id");
        var pkg = Packages.find(id);
        if (pkg == null) throw ApiException.notFound("package not found");
        var releases = Packages.releasesOf(id);
        for (var r : releases) {
            if (!r.url().isBlank()) {
                try { store().deleteArtifact(r.url()); } catch (Exception ignored) { }
            }
        }
        Packages.deleteCascade(id);
        ctx.json(200, Map.of("deleted", id, "releases", releases.size()));
    }
}
