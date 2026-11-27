package com.bb_docs.hermitix.server.db;

import java.util.Map;

/// packages / package_releases 实库化（T-E7-01）：幂等建包/建发布 + 平台过滤查询。
public final class Packages {
    private Packages() {}

    public record PackageRow(String id, String name, String kind, String license, String publisher, String homepage, String createdAt) {}

    public record ReleaseRow(String id, String packageId, String version, String channel, String os, String arch,
                             String format, String sha256, long size, String url, String minAppVersion, String publishedAt) {}

    private static final String PKG_COLS = "id, name, kind, license, publisher, homepage, created_at";
    private static final String REL_COLS = "id, package_id, version, channel, os, arch, format, sha256, size, url, min_app_version, published_at";

    /// 联表行的键（p_*/r_* 别名，避免两表 id 等列名冲突）。
    static PackageRow mapJoinedPackage(Map<String, Object> m) {
        return new PackageRow(String.valueOf(m.get("p_id")), String.valueOf(m.get("p_name")),
                String.valueOf(m.get("p_kind")), String.valueOf(m.get("p_license")),
                m.get("p_publisher") == null ? null : String.valueOf(m.get("p_publisher")),
                m.get("p_homepage") == null ? null : String.valueOf(m.get("p_homepage")),
                String.valueOf(m.get("p_created_at")));
    }

    static ReleaseRow mapJoinedRelease(Map<String, Object> m) {
        Object size = m.get("r_size");
        return new ReleaseRow(String.valueOf(m.get("r_id")), String.valueOf(m.get("r_package_id")),
                String.valueOf(m.get("r_version")), String.valueOf(m.get("r_channel")),
                String.valueOf(m.get("r_os")), String.valueOf(m.get("r_arch")),
                String.valueOf(m.get("r_format")),
                m.get("r_sha256") == null ? "" : String.valueOf(m.get("r_sha256")),
                size == null ? 0L : ((Number) size).longValue(),
                m.get("r_url") == null ? "" : String.valueOf(m.get("r_url")),
                m.get("r_min_app_version") == null ? null : String.valueOf(m.get("r_min_app_version")),
                String.valueOf(m.get("r_published_at")));
    }

    private static PackageRow mapPackage(Map<String, Object> m) {
        return new PackageRow(String.valueOf(m.get("id")), String.valueOf(m.get("name")),
                String.valueOf(m.get("kind")), String.valueOf(m.get("license")),
                m.get("publisher") == null ? null : String.valueOf(m.get("publisher")),
                m.get("homepage") == null ? null : String.valueOf(m.get("homepage")),
                String.valueOf(m.get("created_at")));
    }

    private static ReleaseRow mapRelease(Map<String, Object> m) {
        Object size = m.get("size");
        return new ReleaseRow(String.valueOf(m.get("id")), String.valueOf(m.get("package_id")),
                String.valueOf(m.get("version")), String.valueOf(m.get("channel")),
                String.valueOf(m.get("os")), String.valueOf(m.get("arch")),
                String.valueOf(m.get("format")),
                m.get("sha256") == null ? "" : String.valueOf(m.get("sha256")),
                size == null ? 0L : ((Number) size).longValue(),
                m.get("url") == null ? "" : String.valueOf(m.get("url")),
                m.get("min_app_version") == null ? null : String.valueOf(m.get("min_app_version")),
                String.valueOf(m.get("published_at")));
    }

    /// 按 name 幂等建包：存在即返回既有行（发布 CLI 重复发布不产生重复包）。
    public static PackageRow ensure(String name, String kind, String license, String publisher, String homepage) {
        return Db.inTx(s -> {
            Map<String, Object> cur = Q.one(s, "SELECT " + PKG_COLS + " FROM packages WHERE name = ?", name);
            if (cur != null) return mapPackage(cur);
            String id = java.util.UUID.randomUUID().toString();
            Q.exec(s, "INSERT INTO packages(id, name, kind, license, publisher, homepage) VALUES(?, ?, ?, ?, ?, ?)",
                    id, name, kind, license, publisher, homepage);
            // 不能在此事务内调 findPackage（嵌套会话读不到未提交行）——直接构造返回
            return new PackageRow(id, name, kind, license, publisher, homepage,
                    java.time.LocalDateTime.now().toString());
        });
    }

    public static PackageRow findPackage(String id) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT " + PKG_COLS + " FROM packages WHERE id = ?", id);
            return row == null ? null : mapPackage(row);
        });
    }

    public static java.util.List<PackageRow> listAll() {
        return Db.inTx(s -> {
            var rows = Q.list(s, "SELECT " + PKG_COLS + " FROM packages ORDER BY name");
            var out = new java.util.ArrayList<PackageRow>();
            for (var m : rows) out.add(mapPackage(m));
            return out;
        });
    }

    /// 建 release：同 (package_id, version, channel, os, arch) 幂等返回旧行（制品可重传覆盖）。
    public static ReleaseRow ensureRelease(String packageId, String version, String channel, String os, String arch,
                                           String format, String minAppVersion) {
        return Db.inTx(s -> {
            Map<String, Object> cur = Q.one(s,
                "SELECT " + REL_COLS + " FROM package_releases WHERE package_id = ? AND version = ? AND channel = ? AND os = ? AND arch = ?",
                packageId, version, channel, os, arch);
            if (cur != null) return mapRelease(cur);
            String id = java.util.UUID.randomUUID().toString();
            Q.exec(s, "INSERT INTO package_releases(id, package_id, version, channel, os, arch, format, sha256, size, url, min_app_version, published_at) VALUES(?, ?, ?, ?, ?, ?, ?, '', 0, '', ?, NOW(6))",
                    id, packageId, version, channel, os, arch, format, minAppVersion);
            return new ReleaseRow(id, packageId, version, channel, os, arch, format, "", 0L, "", minAppVersion,
                    java.time.LocalDateTime.now().toString());
        });
    }

    public static ReleaseRow findRelease(String id) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT " + REL_COLS + " FROM package_releases WHERE id = ?", id);
            return row == null ? null : mapRelease(row);
        });
    }

    /// 制品落库成功后回填 sha256/size/url。
    public static void updateArtifact(String releaseId, String sha256, long size, String url) {
        Db.inTx(s -> {
            Q.exec(s, "UPDATE package_releases SET sha256 = ?, size = ?, url = ? WHERE id = ?", sha256, size, url, releaseId);
            return null;
        });
    }

    /// 目录查询（真实联表）：os/arch 精确、channel 精确（空 = 全部）。
    /// 列别名 p_*/r_*：两表同名列（id 等）在 Q 的 Map 键里会互相覆盖。
    public record CatalogEntry(PackageRow pkg, ReleaseRow release) {}

    public static java.util.List<CatalogEntry> catalog(String os, String arch, String channel) {
        String ch = channel == null ? "" : channel;
        return Db.inTx(s -> {
            var rows = Q.list(s,
                "SELECT p.id AS p_id, p.name AS p_name, p.kind AS p_kind, p.license AS p_license," +
                " p.publisher AS p_publisher, p.homepage AS p_homepage, p.created_at AS p_created_at," +
                " r.id AS r_id, r.package_id AS r_package_id, r.version AS r_version, r.channel AS r_channel," +
                " r.os AS r_os, r.arch AS r_arch, r.format AS r_format, r.sha256 AS r_sha256, r.size AS r_size," +
                " r.url AS r_url, r.min_app_version AS r_min_app_version, r.published_at AS r_published_at" +
                " FROM package_releases r JOIN packages p ON p.id = r.package_id" +
                " WHERE r.os = ? AND r.arch = ? AND (? = '' OR r.channel = ?)" +
                " ORDER BY p.name, r.version DESC",
                os, arch, ch, ch);
            var out = new java.util.ArrayList<CatalogEntry>();
            for (var m : rows) out.add(new CatalogEntry(mapJoinedPackage(m), mapJoinedRelease(m)));
            return out;
        });
    }
    /// 按 id 查包（D8 删除前置）
    public static PackageRow find(String id) {
        return Db.inTx(s -> {
            var row = Q.one(s, "SELECT id, name, kind, license, publisher, homepage FROM packages WHERE id = ?", id);
            return row == null ? null : mapPackage(row);
        });
    }

    /// 某包全部 releases（删除前遍历制品）
    public static java.util.List<ReleaseRow> releasesOf(String packageId) {
        return Db.inTx(s -> {
            var rows = Q.list(s, "SELECT id, package_id, version, channel, os, arch, format, sha256, size, url, min_app_version, published_at FROM package_releases WHERE package_id = ?", packageId);
            java.util.List<ReleaseRow> out = new java.util.ArrayList<>();
            for (var r : rows) out.add(mapRelease(r));
            return out;
        });
    }

    /// 级联删除包+releases（制品目录由调用方处理）
    public static void deleteCascade(String packageId) {
        Db.inTx(s -> {
            Q.exec(s, "DELETE FROM package_releases WHERE package_id = ?", packageId);
            Q.exec(s, "DELETE FROM packages WHERE id = ?", packageId);
            return null;
        });
    }
}
