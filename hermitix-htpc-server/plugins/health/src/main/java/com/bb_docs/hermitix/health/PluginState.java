package com.bb_docs.hermitix.health;

/** 插件生命周期状态（对齐 01 §4 状态机：RESOLVED → STARTED / FAILED；停机 STOPPED）。 */
public enum PluginState {
    RESOLVED, STARTED, FAILED, STOPPED
}
