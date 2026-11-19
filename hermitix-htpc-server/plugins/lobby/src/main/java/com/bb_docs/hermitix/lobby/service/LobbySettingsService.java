package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.SettingsMapper;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * 应用设置服务（app_settings 表）：管理端读写运行期配置。
 * <p>注意：registration_open 等身份相关配置以 auth-plugin 为准（CP-1 已实现），
 * 本服务仅承载 lobby 域设置（scrape 凭据、目录开关等）。
 */
public final class LobbySettingsService {

    private final DataAccess data;

    public LobbySettingsService(DataAccess data) {
        this.data = data;
    }

    public String value(String key, String def) {
        String v = data.mapper(SettingsMapper.class).selectValue(key);
        return v == null || v.isBlank() ? def : v;
    }

    public void put(String key, String value) {
        SettingsMapper mapper = data.mapper(SettingsMapper.class);
        if (mapper.selectValue(key) == null) {
            mapper.insert(key, value);
        } else {
            mapper.updateValue(key, value);
        }
    }

    /** 批量读取（管理端 GET /api/admin/settings）。 */
    public Map<String, String> all() {
        Map<String, String> out = new LinkedHashMap<>();
        for (String key : new String[] {"scrape.steam.enabled", "scrape.steam.appid", "catalog.cover.dir",
                "catalog.cover.base_url", "sync.limit", "packages.channel"}) {
            String v = data.mapper(SettingsMapper.class).selectValue(key);
            if (v != null) {
                out.put(key, v);
            }
        }
        return out;
    }
}
