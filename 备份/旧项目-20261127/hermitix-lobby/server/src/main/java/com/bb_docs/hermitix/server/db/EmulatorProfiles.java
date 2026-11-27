package com.bb_docs.hermitix.server.db;

import java.util.Map;

/// emulator_profiles 同步实体（P7，目录中心批次）：user scope + 平台列（os/arch），LWW + 软删。
public final class EmulatorProfiles {
    private EmulatorProfiles() {}

    public record Row(String id, String userId, String name, String systemName, String os, String arch,
                      String executablePath, String argsTemplate, String romExtensions, String launchMode,
                      long version, boolean deleted, String updatedAt) {}

    static Row mapRow(Map<String, Object> m) {
        return new Row(
                String.valueOf(m.get("id")),
                String.valueOf(m.get("user_id")),
                String.valueOf(m.get("name")),
                String.valueOf(m.get("system_name")),
                String.valueOf(m.get("os")),
                String.valueOf(m.get("arch")),
                m.get("executable_path") == null ? null : String.valueOf(m.get("executable_path")),
                m.get("args_template") == null ? null : String.valueOf(m.get("args_template")),
                m.get("rom_extensions") == null ? null : String.valueOf(m.get("rom_extensions")),
                m.get("launch_mode") == null ? "direct" : String.valueOf(m.get("launch_mode")),
                ((Number) m.getOrDefault("version", 1)).longValue(),
                asFlag(m.get("deleted")),
                String.valueOf(m.get("updated_at")));
    }

    /// deleted 列三态容错（同 Games.asFlag：MySQL TINYINT(1) 返回 Boolean）。
    static boolean asFlag(Object v) {
        if (v == null) return false;
        if (v instanceof Boolean b) return b;
        if (v instanceof Number n) return n.intValue() == 1;
        return "true".equals(String.valueOf(v)) || "1".equals(String.valueOf(v));
    }

    private static final String COLS = "id, user_id, name, system_name, os, arch, executable_path, args_template, rom_extensions, launch_mode, version, deleted, updated_at";

    private static Row find(String id, String userId) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s,
                "SELECT " + COLS + " FROM emulator_profiles WHERE id = ? AND user_id = ?", id, userId);
            return row == null ? null : mapRow(row);
        });
    }

    /// LWW 写入；返回最终版本，0 = 冲突未应用。
    public static long upsertIfNewer(String id, String userId, String name, String systemName, String os, String arch,
                                     String executablePath, String argsTemplate, String romExtensions, String launchMode,
                                     long version, boolean force) {
        return Db.inTx(s -> {
            var cur = find(id, userId);
            if (cur == null) {
                Q.exec(s, "INSERT INTO emulator_profiles(id, user_id, name, system_name, os, arch, executable_path, args_template, rom_extensions, launch_mode, version, deleted, updated_at) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, CURRENT_TIMESTAMP(6))",
                        id, userId, name, systemName, os, arch, executablePath, argsTemplate, romExtensions, launchMode, version);
                return version;
            }
            if (force || version > cur.version()) {
                Q.exec(s, "UPDATE emulator_profiles SET name = ?, system_name = ?, os = ?, arch = ?, executable_path = ?, args_template = ?, rom_extensions = ?, launch_mode = ?, version = ?, deleted = 0, updated_at = CURRENT_TIMESTAMP(6) WHERE id = ?",
                        name, systemName, os, arch, executablePath, argsTemplate, romExtensions, launchMode, version, id);
                return version;
            }
            return 0L;
        });
    }

    public static void markDeleted(String id, String userId, long version) {
        Db.inTx(s -> {
            var cur = find(id, userId);
            if (cur == null) {
                Q.exec(s, "INSERT INTO emulator_profiles(id, user_id, name, system_name, os, arch, launch_mode, version, deleted, updated_at) VALUES(?, ?, '', '', '', '', 'direct', ?, 1, CURRENT_TIMESTAMP(6))",
                        id, userId, version);
            } else if (version > cur.version()) {
                Q.exec(s, "UPDATE emulator_profiles SET version = ?, deleted = 1, updated_at = CURRENT_TIMESTAMP(6) WHERE id = ?", version, id);
            }
            return null;
        });
    }
}