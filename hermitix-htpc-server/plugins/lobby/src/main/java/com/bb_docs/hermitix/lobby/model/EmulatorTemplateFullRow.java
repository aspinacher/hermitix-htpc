package com.bb_docs.hermitix.lobby.model;

/** emulator_profile_templates 全列行（A3 from-template / A4 dry-run 用；exe_hints 不上行九列 wire）。 */
public record EmulatorTemplateFullRow(
        String id,
        String name,
        String systemName,
        String backend,
        String os,
        String arch,
        String argsTemplate,
        String romExtensions,
        String launchMode,
        String exeHints,
        String coreExt) {
}
