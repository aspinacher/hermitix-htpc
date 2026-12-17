package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.TrackLyricMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.TrackLyric;
import com.bb_docs.hermitix.music.service.LrcParser;
import com.bb_docs.hermitix.music.service.MusicGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;

/**
 * MUS-15 歌词同步端点（M4，第264轮；媒体域批升级 1:N 多版本）。**须先于 {@link MusicEndpoints} 注册**——宿主路由
 * first-match-wins（RouterImpl.invokeRoute），/api/music/tracks/{id}/lyrics 静态段族不得被后注册
 * 动态段吞掉（media MediaPlayerFeatures 同纪律；回归守护见 MusicLyricsRouteOrderTest）。
 *
 * <p>口径（结合需求文档定稿；LAN 自托管基线，零外部依赖）：
 * <ul>
 *   <li>歌词来源闭集 sidecar/upload/manual：扫描 sidecar .lrc 捡取（MusicScanService）/ 文件上传 / 手动粘贴；
 *       不接在线歌词 API（需求裁决：外联越界，MUS-21 裁剪同因）；</li>
 *   <li>读=共享：与曲目 stream 同语义（findByIdVisible；非属主=不可见=404，music 契约表无 403）；</li>
 *   <li>写=曲目属主：对齐 music 现有属主模型（无 admin 豁免先例，不引入）；</li>
 *   <li>1:N 多版本（媒体域批，V8 唯一键 track_id→(track_id,lang)）：lang=NULL=原文，lang=BCP-47=译文版本；
 *       GET 缺省=主版本（原文优先，旧客户端语义不变），?lang= 选单版本，/lyrics/list 全版本清单；
 *       PUT/DELETE/upload 带 lang 定位版本（DELETE 无 lang 键=删全部，旧语义保留；lang 键出现但为空串=仅删原文行）；
 *       offset_ms 曲目级共享（校准一次全版本同步，Kodi/Navidrome 口径）；</li>
 *   <li>服务端解析：GET 返回 lines[{timeMs,text}]（写入边界已 validate，读出必可解析；
 *       多端同一真相源，≤300ms 同步纪律不依赖各端解析实现）；raw 原文同时以 lyrics 键下发；</li>
 *   <li>无歌词 GET → 404：客户端双轨兜底（LRC 内嵌/同目录，FM-MUS-15「取不到歌词时不遮挡界面」）。</li>
 * </ul>
 */
final class MusicLyricsEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    private MusicLyricsEndpoints() {
    }

    static void register(Router router, MusicEndpoints.Ctx c) {
        Middleware guard = MusicGuard.guard(c.auth());
        router.get("/api/music/tracks/{id}/lyrics", guard, e -> getLyrics(e, c));
        // 静态段 list 与 upload 同族（first-match-wins 下与 {id}/lyrics 不冲突；仍按先特异后宽泛纪律注册）
        router.get("/api/music/tracks/{id}/lyrics/list", guard, e -> listLyrics(e, c));
        router.put("/api/music/tracks/{id}/lyrics", guard, e -> putLyrics(e, c));
        router.delete("/api/music/tracks/{id}/lyrics", guard, e -> deleteLyrics(e, c));
        router.post("/api/music/tracks/{id}/lyrics/upload", guard, e -> uploadLyrics(e, c));
    }

    // ---------- 读取（MU 可见性同 stream） ----------

    private static void getLyrics(HttpExchange e, MusicEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        if (c.data().mapper(TrackMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        // ?lang= 选单版本（空串=原文行）；缺省=主版本（原文优先）——旧客户端不带参语义不变
        String langRaw = e.request().queryParams().get("lang");
        TrackLyric lyric = langRaw == null
                ? c.data().mapper(TrackLyricMapper.class).findByTrackId(id)
                : c.data().mapper(TrackLyricMapper.class).findByTrackIdAndLang(id, normalizeLang(langRaw));
        if (lyric == null) {
            // 双轨兜底信号：客户端转 LRC 内嵌/同目录文件路径（FM-MUS-15 不遮挡纪律）
            throw new ApiException(ErrorCode.NOT_FOUND, "未找到歌词（可走客户端内嵌/同目录 LRC 兜底）");
        }
        e.response().json(200, view(lyric));
    }

    /** 全版本清单（媒体域批 1:N）：主版本在前；无歌词=200+空 items（集合语义，404 留给单数读）。 */
    private static void listLyrics(HttpExchange e, MusicEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        if (c.data().mapper(TrackMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        List<TrackLyric> rows = c.data().mapper(TrackLyricMapper.class).listByTrackId(id);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", rows.stream().map(MusicLyricsEndpoints::view).toList());
        e.response().json(200, out);
    }

    // ---------- 手动粘贴（PUT 幂等 upsert；source=manual） ----------

    private static void putLyrics(HttpExchange e, MusicEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        if (c.data().mapper(TrackMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        JsonNode body = jsonBody(e);
        // 版本定位：body.lang 键出现（非 null）→ (track, lang) 行；未出现 → 主版本行（旧客户端语义不变）
        boolean langKey = body != null && body.hasNonNull("lang");
        String lang = null;
        if (langKey) {
            JsonNode node = body.get("lang");
            if (!node.isTextual()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "lang 必须为字符串");
            }
            lang = normalizeLang(node.asText());
        }
        TrackLyricMapper mapper = c.data().mapper(TrackLyricMapper.class);
        TrackLyric existing = langKey ? mapper.findByTrackIdAndLang(id, lang) : mapper.findByTrackId(id);

        String format = existing == null ? LrcParser.FORMAT_LRC : existing.getFormat();
        if (body != null && body.hasNonNull("format")) {
            JsonNode node = body.get("format");
            if (!node.isTextual()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "format 必须为字符串（lrc/plain）");
            }
            format = node.asText().trim().toLowerCase(Locale.ROOT);
            if (!LrcParser.FORMAT_LRC.equals(format) && !LrcParser.FORMAT_PLAIN.equals(format)) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "format 仅支持 lrc/plain");
            }
        }

        String content = existing == null ? null : existing.getContent();
        boolean contentChanged = false;
        if (body != null && body.hasNonNull("content")) {
            JsonNode node = body.get("content");
            if (!node.isTextual()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "content 必须为字符串");
            }
            content = node.asText();
            if (content.isBlank()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "content 不能为空");
            }
            checkSize(content.getBytes(StandardCharsets.UTF_8).length);
            contentChanged = true;
        } else if (content == null) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "content 必填（首次写入须携带歌词正文）");
        }
        validateFormat(format, content);

        Long offsetMs = existing == null || existing.getOffsetMs() == null ? 0L : existing.getOffsetMs();
        if (body != null && body.hasNonNull("offsetMs")) {
            offsetMs = readOffsetMs(body.get("offsetMs"));
            // 曲目级校准（Kodi/Navidrome 口径）：校准键出现 → 全版本 offset_ms 同步（多版本共享偏移）
            mapper.updateOffsetByTrack(id, offsetMs, LocalDateTime.now());
        }

        // source 溯源：内容被改写 → manual；仅校准/标注更新 → 保留原 source
        String source = existing == null ? "manual" : (contentChanged ? "manual" : existing.getSource());
        upsert(c, id, existing, format, content, source, langKey, lang, offsetMs);
        e.response().json(200, view(langKey ? mapper.findByTrackIdAndLang(id, lang) : mapper.findByTrackId(id)));
    }

    // ---------- 删除（幂等 204；非属主/不可见=404） ----------

    private static void deleteLyrics(HttpExchange e, MusicEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        if (c.data().mapper(TrackMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        // 幂等删除（无歌词亦 204，music favorites remove 同口径）。
        // lang 键缺省=删曲目全部版本（旧行为，旧客户端语义不变）；lang 键出现=仅删该语言版本（空串=原文行）。
        String langRaw = e.request().queryParams().get("lang");
        if (langRaw != null) {
            c.data().mapper(TrackLyricMapper.class).deleteByTrackIdAndLang(id, normalizeLang(langRaw));
        } else {
            c.data().mapper(TrackLyricMapper.class).deleteByTrackId(id);
        }
        e.response().noContent();
    }

    // ---------- 上传（裸 body + query，对齐 /api/music/upload 口径；source=upload） ----------

    private static void uploadLyrics(HttpExchange e, MusicEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        if (c.data().mapper(TrackMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        byte[] body = e.request().body();
        if (body == null || body.length == 0) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空（需歌词文件原始字节）");
        }
        checkSize(body.length);
        Map<String, String> q = e.request().queryParams();
        String format = LrcParser.FORMAT_LRC;
        String filename = q.get("filename");
        if (filename != null && !filename.isBlank()) {
            String name = filename.trim();
            // 单层名字（防 ../ 穿越；对齐 uploadTrack artist/album 校验）
            if (name.contains("/") || name.contains("\\") || name.contains("..")) {
                throw new ApiException(ErrorCode.VALIDATION, "filename 不能含 / \\ 或 ..");
            }
            String lower = name.toLowerCase(Locale.ROOT);
            if (lower.endsWith(".lrc")) {
                format = LrcParser.FORMAT_LRC;
            } else if (lower.endsWith(".txt")) {
                format = LrcParser.FORMAT_PLAIN;
            } else {
                throw new ApiException(ErrorCode.BAD_REQUEST, "filename 扩展名仅支持 .lrc / .txt");
            }
        }
        String content;
        try {
            content = LrcParser.decode(body);
        } catch (IllegalArgumentException encoding) {
            throw new ApiException(ErrorCode.BAD_REQUEST, encoding.getMessage());
        }
        if (content.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "歌词文件内容为空");
        }
        validateFormat(format, content);
        // lang 键（query）定位上传目标版本：缺省=主版本行（旧行为）；出现=该语言版本（空串=原文行）
        String langRaw = q.get("lang");
        boolean langKey = langRaw != null;
        String lang = langKey ? normalizeLang(langRaw) : null;
        TrackLyricMapper mapper = c.data().mapper(TrackLyricMapper.class);
        TrackLyric existing = langKey ? mapper.findByTrackIdAndLang(id, lang) : mapper.findByTrackId(id);
        // 校准偏移曲目级共享：取自主版本行（无主版本=无偏移）；跨内容替换保留（显式重置走 PUT {"offsetMs":0}）
        TrackLyric primary = mapper.findByTrackId(id);
        Long offsetMs = primary == null || primary.getOffsetMs() == null ? 0L : primary.getOffsetMs();
        upsert(c, id, existing, format, content, "upload", langKey, lang, offsetMs);
        e.response().json(200, view(langKey ? mapper.findByTrackIdAndLang(id, lang) : mapper.findByTrackId(id)));
    }

    // ---------- 内部 ----------

    /** 幂等 upsert（1:N）：目标行由调用方定位（existing；null=插入）。langKey 时 lang 写入目标行，
     *  未带 lang 键时保留原行 lang（旧客户端「仅改内容」语义不变）；source 由调用方定。
     *  原文行（lang=NULL）唯一性由本方法保证（先查后写；DB 唯一索引对 NULL 不约束，见 V8 迁移注释）。 */
    private static void upsert(MusicEndpoints.Ctx c, String trackId, TrackLyric existing, String format,
                              String content, String source, boolean langKey, String lang, Long offsetMs) {
        TrackLyricMapper mapper = c.data().mapper(TrackLyricMapper.class);
        LocalDateTime now = LocalDateTime.now();
        if (existing == null) {
            TrackLyric row = new TrackLyric();
            row.setId(UUID.randomUUID().toString());
            row.setTrackId(trackId);
            row.setFormat(format);
            row.setContent(content);
            row.setSource(source);
            row.setLang(langKey ? lang : null);
            row.setOffsetMs(offsetMs);
            row.setCreatedAt(now);
            row.setUpdatedAt(now);
            mapper.insert(row);
            return;
        }
        existing.setFormat(format);
        existing.setContent(content);
        existing.setSource(source);
        existing.setLang(langKey ? lang : existing.getLang());
        existing.setOffsetMs(offsetMs);
        existing.setUpdatedAt(now);
        mapper.update(existing);
    }

    /** 响应形状（camelCase 键，对齐 music 现有 Jackson 口径）：lines 仅 lrc 下发（plain → null）。 */
    static Map<String, Object> view(TrackLyric lyric) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("trackId", lyric.getTrackId());
        out.put("format", lyric.getFormat());
        out.put("source", lyric.getSource());
        out.put("lang", lyric.getLang());
        out.put("offsetMs", lyric.getOffsetMs());
        out.put("lyrics", lyric.getContent());
        out.put("lines", LrcParser.FORMAT_LRC.equals(lyric.getFormat())
                ? LrcParser.parse(lyric.getContent()).stream().map(line -> {
                    Map<String, Object> row = new LinkedHashMap<String, Object>();
                    row.put("timeMs", line.timeMs());
                    row.put("text", line.text());
                    return row;
                  }).toList()
                : null);
        out.put("createdAt", lyric.getCreatedAt());
        out.put("updatedAt", lyric.getUpdatedAt());
        return out;
    }

    /** lang 归一：trim；空串→null（原文行）；超 16 → 400（与 V4 列宽/lang 长度校验同口径）。 */
    private static String normalizeLang(String raw) {
        String lang = raw == null ? null : raw.trim();
        if (lang == null || lang.isEmpty()) {
            return null;
        }
        if (lang.length() > 16) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "lang 长度不得超过 16");
        }
        return lang;
    }

    private static void validateFormat(String format, String content) {
        if (!LrcParser.FORMAT_LRC.equals(format)) {
            return;
        }
        try {
            LrcParser.validate(content);
        } catch (IllegalArgumentException invalid) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "LRC 校验失败: " + invalid.getMessage());
        }
    }

    private static void checkSize(int bytes) {
        if (bytes > LrcParser.MAX_CONTENT_BYTES) {
            throw new ApiException(ErrorCode.PAYLOAD_TOO_LARGE,
                    "歌词内容超过上限（" + LrcParser.MAX_CONTENT_BYTES + " 字节）");
        }
    }

    private static long readOffsetMs(JsonNode node) {
        long value;
        if (node.isNumber() && node.canConvertToLong()) {
            value = node.longValue();
        } else if (node.isTextual()) {
            try {
                value = Long.parseLong(node.asText().trim());
            } catch (NumberFormatException notNumber) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "offsetMs 必须为整数毫秒");
            }
        } else {
            throw new ApiException(ErrorCode.BAD_REQUEST, "offsetMs 必须为整数毫秒");
        }
        if (Math.abs(value) > LrcParser.MAX_OFFSET_MS) {
            throw new ApiException(ErrorCode.BAD_REQUEST,
                    "offsetMs 超出范围（±" + LrcParser.MAX_OFFSET_MS + " 毫秒）");
        }
        return value;
    }

    private static JsonNode jsonBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            return null;
        }
        JsonNode node;
        try {
            node = JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
        if (node == null || !node.isObject()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体必须为 JSON 对象");
        }
        return node;
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }
}
