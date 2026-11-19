package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpHandler;

import java.util.List;
import java.util.Map;

/** GET /plugins：返回 [{id,version,state}] 清单（供控制台，01 §9 / 05 P0-07）。 */
public final class PluginsHandler implements HttpHandler {

    private final PluginInventory inventory;

    public PluginsHandler(PluginInventory inventory) {
        this.inventory = inventory;
    }

    @Override
    public void handle(HttpExchange exchange) {
        List<Map<String, Object>> list = inventory.list().stream().map(PluginRecord::toMap).toList();
        exchange.response().json(200, list);
    }
}
