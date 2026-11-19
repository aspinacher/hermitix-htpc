package com.bb_docs.hermitix.health;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 插件清单快照（供 /plugins 与 /health）。宿主在 P0-10 经 {@link HealthService}
 * 喂入各插件 start/stop 状态；health-plugin 自身 start 时登记自己。
 * 停用的插件保留记录且状态置 STOPPED——控制台可见「停插件状态变化」（05 P0-07 验收）。
 */
public final class PluginInventory {

    private final Map<String, PluginRecord> plugins = new ConcurrentHashMap<>();

    public void started(String id, String version) {
        plugins.put(id, new PluginRecord(id, version, PluginState.STARTED));
    }

    public void failed(String id, String version) {
        plugins.put(id, new PluginRecord(id, version, PluginState.FAILED));
    }

    /** 标记停机（保留条目，state=STOPPED）；不存在则忽略。 */
    public void stopped(String id) {
        PluginRecord prev = plugins.get(id);
        if (prev != null) {
            plugins.put(id, new PluginRecord(prev.id(), prev.version(), PluginState.STOPPED));
        }
    }

    /** 按 id 排序，输出稳定。 */
    public List<PluginRecord> list() {
        List<PluginRecord> out = new ArrayList<>(plugins.values());
        out.sort(Comparator.comparing(PluginRecord::id));
        return out;
    }

    public int size() {
        return plugins.size();
    }

    public void clear() {
        plugins.clear();
    }
}
