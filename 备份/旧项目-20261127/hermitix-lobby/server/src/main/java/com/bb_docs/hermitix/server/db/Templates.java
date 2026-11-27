package com.bb_docs.hermitix.server.db;

import java.util.List;
import java.util.Map;

/// 模拟器注册表（emulator_profile_templates，global scope）。
public final class Templates {
    private Templates() {}

    public static List<Map<String, Object>> list(String os, String arch) {
        return Db.inTx(s -> {
            var rows = Q.list(
                    s,
                    "SELECT id, name, system_name, backend, os, arch, args_template, rom_extensions, launch_mode, exe_hints, core_ext FROM emulator_profile_templates WHERE deleted = 0");
            var out = new java.util.ArrayList<Map<String, Object>>();
            for (var r : rows) {
                var m = (Map<String, Object>) r;
                String rowOs = String.valueOf(m.get("os"));
                String rowArch = String.valueOf(m.get("arch"));
                if (!os.isEmpty() && !rowOs.equalsIgnoreCase(os)) continue;
                if (!arch.isEmpty() && !rowArch.equalsIgnoreCase(arch)) continue;
                out.add(Map.of(
                        "id", String.valueOf(m.get("id")),
                        "name", String.valueOf(m.get("name")),
                        "system", String.valueOf(m.get("system_name")),
                        "backend", String.valueOf(m.get("backend")),
                        "os", rowOs,
                        "arch", rowArch,
                        "argsTemplate", String.valueOf(m.get("args_template")),
                        "romExtensions", String.valueOf(m.get("rom_extensions")),
                        "launchMode", String.valueOf(m.get("launch_mode"))
                ));
            }
            return out;
        });
    }
}