package com.bb_docs.hermitix.health;

import java.util.LinkedHashMap;
import java.util.Map;

/** /plugins 与 /health 插件清单条目：id/version/state（01 §4、§9）。 */
public record PluginRecord(String id, String version, PluginState state) {

    public Map<String, Object> toMap() {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", id);
        m.put("version", version);
        m.put("state", state.name());
        return m;
    }
}
