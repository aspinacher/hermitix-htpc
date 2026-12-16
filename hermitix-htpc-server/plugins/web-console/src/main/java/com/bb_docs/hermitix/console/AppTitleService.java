package com.bb_docs.hermitix.console;

import com.bb_docs.hermitix.console.mapper.AppSettingMapper;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

/**
 * 应用标题（品牌）持久化服务：app_settings 表，键 {@link #KEY}。
 *
 * <p>为什么不用 ConfigEndpoints（/api/admin/config）：那条通道运行时仅内存、
 * 重启即丢（容器 yml 只读挂载，见 ConfigEndpoints persisted=false 注记）；标题需要
 * 跨重启持久，故按 storage profiles 范式建独立持久表（web-console 自有 Flyway
 * history 表 flyway_schema_history_web_console，V1__app_settings.sql 建 app_settings）。
 *
 * <p>读路径：内存缓存优先；未命中查库；库异常或未配置回落默认标题（标题不得让页面不可用）。
 * 写路径：校验（trim/非空/长度上限）→ 服务层 upsert → 刷新缓存。
 */
public final class AppTitleService {

    /** app_settings 键：应用标题。 */
    public static final String KEY = "app.title";

    /** 未配置时的默认标题（hermitix-htpc 项目的显示名）。 */
    public static final String DEFAULT_TITLE = "Hermitix HTPC";

    /** 标题长度上限（防异常输入撑破页眉；与 setting_value 列宽预算一致）。 */
    static final int MAX_LENGTH = 64;

    private final DataAccess data;

    /** 内存缓存：null=尚未加载。平台级全局单值，volatile 读写即够。 */
    private volatile String cached;

    public AppTitleService(DataAccess data) {
        this.data = data;
    }

    /** 当前标题；未配置或库不可用返回 {@link #DEFAULT_TITLE}。 */
    public String title() {
        String current = cached;
        if (current != null && !current.isBlank()) {
            return current;
        }
        try {
            String stored = data.mapper(AppSettingMapper.class).findByKey(KEY);
            if (stored != null && !stored.isBlank()) {
                cached = stored;
                return stored;
            }
        } catch (RuntimeException failure) {
            // 库未就绪/异常：回落默认标题，不向请求层抛错
        }
        return DEFAULT_TITLE;
    }

    /**
     * 保存标题（管理端）。校验失败抛 ApiException(VALIDATION)；成功刷新缓存并返回落库值。
     *
     * @param rawTitle 原始输入（允许首尾空白，落库前 trim）
     * @param actor    操作者（审计用；空回落 "admin"）
     */
    public String save(String rawTitle, String actor) {
        String title = normalize(rawTitle);
        String by = (actor == null || actor.isBlank()) ? "admin" : actor;
        AppSettingMapper mapper = data.mapper(AppSettingMapper.class);
        if (mapper.findByKey(KEY) == null) {
            mapper.insert(KEY, title, by);
        } else {
            mapper.update(KEY, title, by);
        }
        cached = title;
        return title;
    }

    static String normalize(String rawTitle) {
        String title = rawTitle == null ? "" : rawTitle.trim();
        if (title.isEmpty()) {
            throw ApiException.validation("title must not be empty");
        }
        if (title.length() > MAX_LENGTH) {
            throw ApiException.validation("title must not exceed " + MAX_LENGTH + " characters");
        }
        return title;
    }
}
