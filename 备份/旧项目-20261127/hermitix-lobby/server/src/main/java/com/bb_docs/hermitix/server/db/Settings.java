package com.bb_docs.hermitix.server.db;

import java.util.Map;

/// app_settings 全局设置访问。
public final class Settings {
    private Settings() {}

    public static boolean registrationOpen() {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT settings_value FROM app_settings WHERE settings_key = ?", "registration_open");
            if (row == null) return true;
            return !"false".equals(String.valueOf(row.get("settings_value")));
        });
    }

    public static void setRegistrationOpen(boolean open) {
        Db.inTx(s -> {
            int n = Q.exec(s, "UPDATE app_settings SET settings_value = ? WHERE settings_key = ?", open ? "true" : "false", "registration_open");
            if (n == 0) {
                Q.exec(s, "INSERT INTO app_settings(settings_key, settings_value) VALUES(?, ?)", "registration_open", open ? "true" : "false");
            }
            return null;
        });
    }
}
