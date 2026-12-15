package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.EmulatorProfileMapper;
import com.bb_docs.hermitix.lobby.mapper.EmulatorTemplateMapper;
import com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper;
import com.bb_docs.hermitix.lobby.model.EmulatorProfileRow;
import com.bb_docs.hermitix.lobby.model.EmulatorTemplateFullRow;
import com.bb_docs.hermitix.lobby.model.JournalEntry;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * 我的模拟器 profiles 服务（契约四节 A1/A2/A3/A4/A6）。
 * <p>emulator_profile 是同步实体（LobbySyncService.SUPPORTED_ENTITIES 含之）：
 * 用户侧写按 C8 同源原则补 sync_journal，保证桌面端 pull 增量一致。
 */
public final class LobbyEmulatorProfileService {

    private static final ObjectMapper JSON = new ObjectMapper();

    private final DataAccess data;

    public LobbyEmulatorProfileService(DataAccess data) {
        this.data = data;
    }

    /** A2：本人 profiles 列表（未软删）。 */
    public List<Map<String, Object>> list(long userId) {
        List<Map<String, Object>> out = new ArrayList<>();
        for (EmulatorProfileRow row : data.mapper(EmulatorProfileMapper.class).selectActiveByUser(userId)) {
            out.add(profileResult(row));
        }
        return out;
    }

    /** A2：建 profile；name/systemName/os 必填。 */
    public Map<String, Object> create(long userId, Map<String, Object> body) {
        String name = requireNonBlank(str(body.get("name")), "name");
        String systemName = requireNonBlank(str(body.get("systemName")), "systemName");
        String os = requireNonBlank(str(body.get("os")), "os");
        String arch = blankToDefault(str(body.get("arch")), "x64");
        String launchMode = blankToDefault(str(body.get("launchMode")), "direct");
        EmulatorProfileRow row = new EmulatorProfileRow(UUID.randomUUID().toString(), userId,
                name.trim(), systemName.trim(), os.trim(), arch,
                blankToNull(str(body.get("executablePath"))), blankToNull(str(body.get("argsTemplate"))),
                blankToNull(str(body.get("romExtensions"))), launchMode, 1L, false, Instant.now());
        data.mapper(EmulatorProfileMapper.class).insert(row);
        journal(userId, row, "upsert");
        return profileResult(row);
    }

    /** A2：本人 profile 全字段可改（null 不改）。 */
    public Map<String, Object> update(long userId, String id, Map<String, Object> body) {
        EmulatorProfileMapper mapper = data.mapper(EmulatorProfileMapper.class);
        EmulatorProfileRow existing = mapper.selectByIdAndUser(id, userId);
        if (existing == null || existing.deleted()) {
            throw new ApiException(ErrorCode.NOT_FOUND, "profile 不存在: " + id);
        }
        EmulatorProfileRow merged = new EmulatorProfileRow(existing.id(), userId,
                pick(body, "name", existing.name()),
                pick(body, "systemName", existing.systemName()),
                pick(body, "os", existing.os()),
                pick(body, "arch", existing.arch()),
                body.containsKey("executablePath") ? blankToNull(str(body.get("executablePath"))) : existing.executablePath(),
                body.containsKey("argsTemplate") ? blankToNull(str(body.get("argsTemplate"))) : existing.argsTemplate(),
                body.containsKey("romExtensions") ? blankToNull(str(body.get("romExtensions"))) : existing.romExtensions(),
                pick(body, "launchMode", existing.launchMode()),
                existing.version() + 1, false, Instant.now());
        mapper.update(merged);
        journal(userId, merged, "upsert");
        return profileResult(merged);
    }

    /** A6：软删本人 profile。 */
    public Map<String, Object> delete(long userId, String id) {
        EmulatorProfileMapper mapper = data.mapper(EmulatorProfileMapper.class);
        EmulatorProfileRow existing = mapper.selectByIdAndUser(id, userId);
        if (existing == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "profile 不存在: " + id);
        }
        if (!existing.deleted()) {
            long version = existing.version() + 1;
            mapper.updateTombstone(id, userId, version);
            journal(userId, existing, "delete");
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "deleted");
        out.put("id", id);
        return out;
    }

    /** A3：从模板复制生成 profile（systemName/argsTemplate/romExtensions/launchMode/os/arch）；名字默认模板名。 */
    public Map<String, Object> fromTemplate(long userId, String templateId, String name, String executablePath) {
        EmulatorTemplateFullRow template = data.mapper(EmulatorTemplateMapper.class).selectFullById(requireNonBlank(templateId, "templateId"));
        if (template == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "模板不存在: " + templateId);
        }
        String profileName = name == null || name.isBlank() ? template.name() : name.trim();
        EmulatorProfileRow row = new EmulatorProfileRow(UUID.randomUUID().toString(), userId,
                profileName, template.systemName(), template.os(), template.arch(),
                executablePath == null || executablePath.isBlank() ? null : executablePath.trim(),
                template.argsTemplate(), template.romExtensions(), template.launchMode(),
                1L, false, Instant.now());
        data.mapper(EmulatorProfileMapper.class).insert(row);
        journal(userId, row, "upsert");
        return profileResult(row);
    }

    /**
     * A4 dry-run：渲染 argsTemplate（{rom}→romPath、{core}→corePath 或模板默认），只渲染不执行。
     * <p>argsTemplate 缺省时按 systemName 回落匹配模板；{core} 缺省取模板 exe_hints 首项。
     */
    public Map<String, Object> dryRun(long userId, String id, String romPath, String corePath) {
        EmulatorProfileRow profile = data.mapper(EmulatorProfileMapper.class).selectByIdAndUser(id, userId);
        if (profile == null || profile.deleted()) {
            throw new ApiException(ErrorCode.NOT_FOUND, "profile 不存在: " + id);
        }
        String argsTemplate = profile.argsTemplate();
        String defaultCore = "";
        if (argsTemplate == null || argsTemplate.isBlank()) {
            EmulatorTemplateFullRow template = findTemplateBySystemName(profile.systemName());
            if (template != null) {
                argsTemplate = template.argsTemplate();
                defaultCore = firstExeHint(template.exeHints());
            }
        }
        if (argsTemplate == null) {
            argsTemplate = "";
        }
        String core = corePath != null && !corePath.isBlank() ? corePath.trim() : defaultCore;
        String command = argsTemplate
                .replace("{rom}", romPath == null ? "" : romPath.trim())
                .replace("{core}", core == null ? "" : core);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("command", command);
        out.put("ok", true);
        return out;
    }

    // ---------------------------------------------------------------- 内部工具

    private EmulatorTemplateFullRow findTemplateBySystemName(String systemName) {
        if (systemName == null || systemName.isBlank()) {
            return null;
        }
        for (com.bb_docs.hermitix.lobby.model.EmulatorTemplateRow row
                : data.mapper(EmulatorTemplateMapper.class).selectFiltered(null, null)) {
            if (systemName.equals(row.systemName())) {
                return data.mapper(EmulatorTemplateMapper.class).selectFullById(row.id());
            }
        }
        return null;
    }

    private static String firstExeHint(String exeHints) {
        if (exeHints == null || exeHints.isBlank()) {
            return "";
        }
        try {
            List<?> list = JSON.readValue(exeHints, List.class);
            if (!list.isEmpty() && list.get(0) != null) {
                return String.valueOf(list.get(0));
            }
        } catch (Exception ignored) {
            // 非 JSON 形态按空默认
        }
        return "";
    }

    private void journal(long userId, EmulatorProfileRow row, String op) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("name", row.name());
        payload.put("system_name", row.systemName());
        payload.put("os", row.os());
        payload.put("arch", row.arch());
        payload.put("executable_path", row.executablePath());
        payload.put("args_template", row.argsTemplate());
        payload.put("rom_extensions", row.romExtensions());
        payload.put("launch_mode", row.launchMode());
        String json;
        try {
            json = JSON.writeValueAsString(payload);
        } catch (Exception failure) {
            json = "{}";
        }
        data.mapper(SyncJournalMapper.class).append(
                JournalEntry.of(userId, "emulator_profile", row.id(), op, row.version(), json));
    }

    private static Map<String, Object> profileResult(EmulatorProfileRow row) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", row.id());
        out.put("name", row.name());
        out.put("systemName", row.systemName());
        out.put("os", row.os());
        out.put("arch", row.arch());
        out.put("executablePath", row.executablePath());
        out.put("argsTemplate", row.argsTemplate());
        out.put("romExtensions", row.romExtensions());
        out.put("launchMode", row.launchMode());
        out.put("version", row.version());
        return out;
    }

    private static String pick(Map<String, Object> body, String key, String fallback) {
        if (!body.containsKey(key) || body.get(key) == null) {
            return fallback;
        }
        String value = str(body.get(key));
        return value == null || value.isBlank() ? fallback : value;
    }

    private static String requireNonBlank(String value, String field) {
        if (value == null || value.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, field + " 必填");
        }
        return value;
    }

    private static String blankToDefault(String value, String def) {
        return value == null || value.isBlank() ? def : value.trim();
    }

    private static String blankToNull(String value) {
        return value == null || value.isBlank() ? null : value.trim();
    }

    private static String str(Object value) {
        return value == null ? null : String.valueOf(value);
    }
}
