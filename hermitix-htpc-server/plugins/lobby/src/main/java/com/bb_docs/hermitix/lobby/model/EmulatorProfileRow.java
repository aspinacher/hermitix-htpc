package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** emulator_profiles 行（同步实体，列以 schema-init 为准：user_id/arch/system_name，04 §5）。 */
public record EmulatorProfileRow(
        String id,
        long userId,
        String name,
        String systemName,
        String os,
        String arch,
        String executablePath,
        String argsTemplate,
        String romExtensions,
        String launchMode,
        long version,
        boolean deleted,
        Instant updatedAt) {
}
