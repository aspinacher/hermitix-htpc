package com.bb_docs.hermitix.lobby.model;

/** emulator_profile_templates 线路上行字段（历史 wire 九列；exe_hints/core_ext 入库不上行，L-19 备案）。 */
public record EmulatorTemplateRow(
        String id,
        String name,
        String systemName,
        String backend,
        String os,
        String arch,
        String argsTemplate,
        String romExtensions,
        String launchMode) {
}
