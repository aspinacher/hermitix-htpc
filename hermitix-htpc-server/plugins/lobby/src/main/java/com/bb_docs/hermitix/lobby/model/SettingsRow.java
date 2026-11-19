package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** app_settings 行（k/v；registration_open 兼容视图，实际开关以 auth-plugin 配置为准）。 */
public record SettingsRow(
        String settingsKey,
        String settingsValue,
        Instant updatedAt) {
}
