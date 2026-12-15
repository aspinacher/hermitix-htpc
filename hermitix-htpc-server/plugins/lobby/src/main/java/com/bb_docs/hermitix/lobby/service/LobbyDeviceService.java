package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.DeviceMapper;
import com.bb_docs.hermitix.lobby.mapper.EmulatorTemplateMapper;
import com.bb_docs.hermitix.lobby.model.DeviceRow;
import com.bb_docs.hermitix.lobby.model.EmulatorTemplateRow;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * 设备注册与覆盖服务（契约五节 A7/A9）。
 * <p>替代原 /api/devices 空壳；devices 表为真实现。契约 C8：devices 不写 sync_journal。
 */
public final class LobbyDeviceService {

    private static final Logger LOG = LoggerFactory.getLogger(LobbyDeviceService.class);
    private static final ObjectMapper JSON = new ObjectMapper();

    private final DataAccess data;

    public LobbyDeviceService(DataAccess data) {
        this.data = data;
    }

    /**
     * 注册（upsert）：无 id 服务端生成；有 id 但属他人 → 403（不泄露存在性用 404 亦可，契约允许 403/404）。
     * last_seen_at=now，返回设备。
     */
    public Map<String, Object> register(long userId, Map<String, Object> body) {
        String name = str(body.get("name"));
        if (name == null || name.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "name 必填");
        }
        if (name.trim().length() > 128) {
            throw new ApiException(ErrorCode.VALIDATION, "设备名过长（最大 128 字符）");
        }
        DeviceMapper mapper = data.mapper(DeviceMapper.class);
        String id = str(body.get("id"));
        String os = blankToNull(str(body.get("os")));
        String arch = blankToNull(str(body.get("arch")));
        Instant now = Instant.now();
        if (id == null || id.isBlank()) {
            id = UUID.randomUUID().toString();
            DeviceRow row = new DeviceRow(id, userId, name.trim(), os, arch, null, now, now);
            mapper.insert(row);
            return deviceResult(row);
        }
        DeviceRow existing = mapper.selectById(id.trim());
        if (existing != null && existing.userId() != userId) {
            throw new ApiException(ErrorCode.FORBIDDEN, "设备不属于当前用户");
        }
        if (existing == null) {
            DeviceRow row = new DeviceRow(id.trim(), userId, name.trim(), os, arch, null, now, now);
            mapper.insert(row);
            return deviceResult(row);
        }
        DeviceRow merged = new DeviceRow(existing.id(), userId, name.trim(),
                os == null ? existing.os() : os,
                arch == null ? existing.arch() : arch,
                existing.cachedCores(), now, existing.createdAt());
        mapper.update(merged);
        return deviceResult(mapper.selectById(merged.id()));
    }

    /** 本人设备列表：[{id,name,os,arch,cachedCores:[{templateId,version}],lastSeenAt}]。 */
    public List<Map<String, Object>> list(long userId) {
        List<Map<String, Object>> out = new ArrayList<>();
        for (DeviceRow row : data.mapper(DeviceMapper.class).selectByUser(userId)) {
            out.add(deviceResult(row));
        }
        return out;
    }

    /** 上报已缓存 core（A9）：整体替换 cached_cores JSON；非本人 → 403/404。 */
    public Map<String, Object> reportCache(long userId, String id, List<Map<String, Object>> cores) {
        DeviceRow existing = requireOwnDevice(userId, id);
        List<Map<String, Object>> normalized = new ArrayList<>();
        if (cores != null) {
            for (Map<String, Object> core : cores) {
                String templateId = str(core.get("templateId"));
                if (templateId == null || templateId.isBlank()) {
                    continue;
                }
                Map<String, Object> item = new LinkedHashMap<>();
                item.put("templateId", templateId.trim());
                item.put("version", str(core.get("version")));
                normalized.add(item);
            }
        }
        String json;
        try {
            json = JSON.writeValueAsString(normalized);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.INTERNAL, "cachedCores 序列化失败: " + failure.getMessage());
        }
        data.mapper(DeviceMapper.class).updateCachedCores(existing.id(), userId, json);
        return deviceResult(data.mapper(DeviceMapper.class).selectById(existing.id()));
    }

    /** 删本人设备；不存在 → 404；非本人 → 403。 */
    public Map<String, Object> delete(long userId, String id) {
        requireOwnDevice(userId, id);
        data.mapper(DeviceMapper.class).deleteByIdAndUser(id, userId);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "deleted");
        out.put("id", id);
        return out;
    }

    /** A7 覆盖矩阵：{devices:[{id,user,os,arch,cachedCoreIds}], templates:[{id,name,systemName}]}。 */
    public Map<String, Object> coverage() {
        List<Map<String, Object>> devices = new ArrayList<>();
        for (DeviceRow row : data.mapper(DeviceMapper.class).selectAll()) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("id", row.id());
            item.put("user", row.userId());
            item.put("os", row.os());
            item.put("arch", row.arch());
            item.put("cachedCoreIds", templateIdsOf(row.cachedCores()));
            devices.add(item);
        }
        List<Map<String, Object>> templates = new ArrayList<>();
        for (EmulatorTemplateRow row : data.mapper(EmulatorTemplateMapper.class).selectFiltered(null, null)) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("id", row.id());
            item.put("name", row.name());
            item.put("systemName", row.systemName());
            templates.add(item);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("devices", devices);
        out.put("templates", templates);
        return out;
    }

    // ---------------------------------------------------------------- 内部工具

    private DeviceRow requireOwnDevice(long userId, String id) {
        if (id == null || id.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "设备 id 必填");
        }
        DeviceRow existing = data.mapper(DeviceMapper.class).selectById(id.trim());
        if (existing == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "设备不存在: " + id);
        }
        if (existing.userId() != userId) {
            throw new ApiException(ErrorCode.FORBIDDEN, "设备不属于当前用户");
        }
        return existing;
    }

    private static Map<String, Object> deviceResult(DeviceRow row) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", row.id());
        out.put("name", row.name());
        out.put("os", row.os());
        out.put("arch", row.arch());
        out.put("cachedCores", coresOf(row.cachedCores()));
        out.put("lastSeenAt", row.lastSeenAt());
        return out;
    }

    private static List<Map<String, Object>> coresOf(String cachedCores) {
        if (cachedCores == null || cachedCores.isBlank()) {
            return List.of();
        }
        try {
            return JSON.readValue(cachedCores, new TypeReference<List<Map<String, Object>>>() { });
        } catch (Exception failure) {
            LOG.warn("cached_cores JSON 解析失败，按空列表返回: {}", failure.getMessage());
            return List.of();
        }
    }

    private static List<String> templateIdsOf(String cachedCores) {
        List<String> out = new ArrayList<>();
        for (Map<String, Object> core : coresOf(cachedCores)) {
            Object templateId = core.get("templateId");
            if (templateId != null) {
                out.add(String.valueOf(templateId));
            }
        }
        return out;
    }

    private static String str(Object value) {
        return value == null ? null : String.valueOf(value);
    }

    private static String blankToNull(String value) {
        return value == null || value.isBlank() ? null : value.trim();
    }
}
