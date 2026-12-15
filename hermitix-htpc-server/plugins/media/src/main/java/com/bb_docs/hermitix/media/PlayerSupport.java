package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.net.MediaReply;
import com.bb_docs.hermitix.media.service.AuthFlow;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * 播放器侧功能点端点（{@link MediaPlayerFeatures}：MED-05 收藏 / MED-13 字幕 / MED-14 音轨 / MED-25 跳片头片尾）共享助手。
 *
 * <p>口径与 MediaEndpoints 一致：
 * <ul>
 *   <li>错误一律 MediaReply 直出（media 平铺 {code,message} 信封；不抛 ApiException——那会走宿主信封，双路识别成本）；</li>
 *   <li>写权限 = 条目归属者或 admin（{@link MediaEndpoints#canDelete} 同口径）；读 = 共享（与 getMedia 同语义）；</li>
 *   <li>业务归属用户 = Principal.userId()，无 Principal 回落 'local'（与 AuthFlow.userIdOf 同语义）。</li>
 * </ul>
 */
final class PlayerSupport {

    private static final ObjectMapper JSON = new ObjectMapper();

    private PlayerSupport() {
    }

    /** 请求体 JSON（空体 → 空 map；解析失败 → 宿主 BAD_REQUEST 信封，与 MediaEndpoints.readJson 同口径）。 */
    static Map<String, Object> readJson(HttpExchange e) {
        byte[] raw = e.request().body();
        if (raw == null || raw.length == 0) {
            return new LinkedHashMap<>();
        }
        try {
            return JSON.readValue(raw, new com.fasterxml.jackson.core.type.TypeReference<Map<String, Object>>() { });
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体 JSON 解析失败: " + failure.getMessage());
        }
    }

    static String text(Object v) {
        return v == null ? null : String.valueOf(v);
    }

    /** 整数解析：Number 直取；字符串数字容忍；其余（含 null/非法）→ null（调用方区分「缺失」与「非法」自行判 400）。 */
    static Integer integer(Object v) {
        if (v instanceof Number number) {
            return number.intValue();
        }
        if (v instanceof String s && !s.isBlank()) {
            try {
                return Integer.parseInt(s.trim());
            } catch (NumberFormatException failure) {
                return null;
            }
        }
        return null;
    }

    /** 业务归属用户（无 Principal 回落 'local'；guard 在位时 Principal 必在）。 */
    static String userId(HttpExchange e, AuthService auth) {
        return AuthFlow.userIdOf(e, auth, null);
    }

    /** 查条目；不存在写 404 并返回 null（调用方见 null 即 return）。 */
    static MediaItem findItem(HttpExchange e, MediaEndpoints.Ctx c, String id) {
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(id);
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
        }
        return item;
    }

    /** 写路径：条目存在且当前用户为归属者/admin；否则已写 404/403 并返回 null。 */
    static MediaItem requireWritable(HttpExchange e, MediaEndpoints.Ctx c, String id) {
        MediaItem item = findItem(e, c, id);
        if (item == null) {
            return null;
        }
        if (!MediaEndpoints.canDelete(AuthFlow.principalOf(e, c.auth()), item)) {
            MediaReply.error(e.response(), 403, "forbidden", "仅媒体归属者或管理员可操作");
            return null;
        }
        return item;
    }
}