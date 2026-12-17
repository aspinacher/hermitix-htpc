package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaSubtitleMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.MediaSubtitle;
import com.bb_docs.hermitix.media.mapper.MediaSubtitlePrefMapper;
import com.bb_docs.hermitix.media.model.MediaSubtitlePref;
import com.bb_docs.hermitix.media.net.MediaReply;
import com.bb_docs.hermitix.media.service.AuthFlow;
import com.bb_docs.hermitix.media.service.EmbeddedSubtitleExtractor;
import com.bb_docs.hermitix.media.service.SubtitleConverter;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;

/**
 * MED-13 字幕（条目关联字幕 .srt/.vtt/.ass）：上传/挂载、列表、内容读取（含 srt→vtt 服务端转换）、改名、删除。
 *
 * <p>口径：
 * <ul>
 *   <li>写（挂载/改名/删除/提取）= 归属者或 admin；读 = 共享（与 getMedia 同语义）；</li>
 *   <li>内容二选一：{@code content}（UTF-8 文本内联，≤2MiB，服务端存 S3）或 {@code object_key}（客户端已预签名直传）；</li>
 *   <li>内容读取默认按存储格式原样下发；{@code ?format=vtt} 触发 srt→vtt 服务端转换（ass 不支持转换 → 400）；</li>
 *   <li>内嵌软字幕提取（POST .../subtitles/extract）：ffmpeg 路径，**真实提取待验证**（见 EmbeddedSubtitleExtractor）。</li>
 * </ul>
 */
final class MediaSubtitleEndpoints {

    private static final Logger LOG = LoggerFactory.getLogger(MediaSubtitleEndpoints.class);

    /** 内联字幕内容上限：2 MiB（字幕是小文件；超限 413，防大对象灌入）。 */
    static final int MAX_INLINE_CONTENT_BYTES = 2 * 1024 * 1024;

    private MediaSubtitleEndpoints() {
    }

    static void register(Router router, MediaEndpoints.Ctx c) {
        Middleware guard = AuthFlow.guard(c.auth());
        router.get("/api/media/{id}/subtitles", guard, e -> list(e, c));
        router.post("/api/media/{id}/subtitles", guard, e -> attach(e, c));
        router.post("/api/media/{id}/subtitles/extract", guard, e -> extract(e, c));
        router.get("/api/media/{id}/subtitles/{subId}", guard, e -> content(e, c));
        router.put("/api/media/{id}/subtitles/{subId}", guard, e -> update(e, c));
        router.delete("/api/media/{id}/subtitles/{subId}", guard, e -> remove(e, c));
        // 字幕用户偏好（媒体域批：仿 media_audio_pref 同构；与 {subId} 变量段为不同字面段，无吞并风险）
        router.get("/api/media/{id}/subtitle-pref", guard, e -> prefGet(e, c));
        router.put("/api/media/{id}/subtitle-pref", guard, e -> prefPut(e, c));
    }

    /** 字幕列表（条目不存在 404）。 */
    private static void list(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.findItem(e, c, id) == null) {
            return;
        }
        MediaReply.json(e.response(), c.data().mapper(MediaSubtitleMapper.class).listByItem(id));
    }

    /** 挂载字幕（content 内联或 object_key 已传；二选一；format 必填 srt/vtt/ass）。 */
    private static void attach(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        MediaItem item = PlayerSupport.requireWritable(e, c, id);
        if (item == null) {
            return;
        }
        Map<String, Object> body = PlayerSupport.readJson(e);
        String format = normalizeFormat(PlayerSupport.text(body.get("format")));
        if (format == null) {
            MediaReply.badRequest(e.response(), "format 必填且仅支持 srt/vtt/ass");
            return;
        }
        String content = body.get("content") == null ? null : String.valueOf(body.get("content"));
        String objectKey = PlayerSupport.text(body.get("object_key"));
        boolean hasContent = content != null && !content.isEmpty();
        boolean hasKey = objectKey != null && !objectKey.isBlank();
        if (hasContent == hasKey) {
            MediaReply.badRequest(e.response(), "content 与 object_key 二选一（且必填其一）");
            return;
        }
        MediaSubtitleMapper mapper = c.data().mapper(MediaSubtitleMapper.class);
        MediaSubtitle row = new MediaSubtitle();
        row.setId(UUID.randomUUID().toString());
        row.setItemId(id);
        row.setUserId(PlayerSupport.userId(e, c.auth()));
        row.setFormat(format);
        row.setLabel(PlayerSupport.text(body.get("label")));
        row.setLang(PlayerSupport.text(body.get("lang")));
        row.setEmbedded(false);
        if (hasContent) {
            byte[] bytes = content.getBytes(StandardCharsets.UTF_8);
            if (bytes.length > MAX_INLINE_CONTENT_BYTES) {
                MediaReply.payloadTooLarge(e.response(), "字幕内容超过上限（" + MAX_INLINE_CONTENT_BYTES + " 字节）");
                return;
            }
            String key = "subtitles/" + id + "/" + UUID.randomUUID() + "." + format;
            c.storage().put(key, bytes, contentTypeFor(format));
            row.setObjectKey(key);
        } else {
            String extension = extensionOf(objectKey);
            if (extension != null && !extension.equals(format)) {
                MediaReply.badRequest(e.response(), "object_key 扩展名（." + extension + "）与 format（" + format + "）不一致");
                return;
            }
            if (!c.storage().exists(objectKey)) {
                MediaReply.badRequest(e.response(), "字幕对象不存在: " + objectKey);
                return;
            }
            row.setObjectKey(objectKey);
        }
        mapper.insert(row);
        MediaReply.json(e.response(), 201, mapper.findById(row.getId()));
    }

    /**
     * 内嵌软字幕提取（ffmpeg -map 0:s:N；**真实提取待验证**——需 dev01 ffmpeg + 含内嵌字幕的 mkv）。
     * 失败对外固定文案（细节只进日志；预签名直链禁入响应/日志外泄面）。
     */
    private static void extract(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        MediaItem item = PlayerSupport.requireWritable(e, c, id);
        if (item == null) {
            return;
        }
        Map<String, Object> body = PlayerSupport.readJson(e);
        Integer trackIndex = PlayerSupport.integer(body.get("track_index"));
        if (trackIndex == null || trackIndex < 0) {
            MediaReply.badRequest(e.response(), "track_index 必填且 ≥0");
            return;
        }
        String format = normalizeFormat(PlayerSupport.text(body.get("format")));
        if (format == null) {
            format = SubtitleConverter.FORMAT_SRT;
        }
        try {
            EmbeddedSubtitleExtractor extractor = new EmbeddedSubtitleExtractor(c.data(), c.cfg(), c.storage());
            MediaSubtitle row = extractor.extractAndRegister(item, trackIndex, format);
            MediaReply.json(e.response(), 201, row);
        } catch (IllegalStateException failure) {
            LOG.warn("内嵌字幕提取失败 item={} track={} detail={}", id, trackIndex, failure.getMessage());
            MediaReply.serviceUnavailable(e.response(), "subtitle_extract_failed",
                    "字幕轨提取失败（可能为图形字幕或容器不支持；可改用外挂字幕上传）");
        }
    }

    /** 内容读取（默认存储格式原样；?format=vtt 时 srt→vtt 服务端转换；对象缺失 503）。 */
    private static void content(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        String subId = e.request().pathVar("subId");
        if (PlayerSupport.findItem(e, c, id) == null) {
            return;
        }
        MediaSubtitle sub = c.data().mapper(MediaSubtitleMapper.class).findById(subId);
        if (sub == null || !id.equals(sub.getItemId())) {
            MediaReply.notFound(e.response(), "字幕不存在");
            return;
        }
        String want = e.request().queryParams().get("format");
        if (want != null && !want.isBlank()) {
            String requested = normalizeFormat(want);
            if (requested == null) {
                MediaReply.badRequest(e.response(), "format 仅支持 srt/vtt/ass");
                return;
            }
            if (!requested.equals(sub.getFormat())) {
                if (SubtitleConverter.FORMAT_VTT.equals(requested) && SubtitleConverter.FORMAT_SRT.equals(sub.getFormat())) {
                    serveConvertedVtt(e, c, sub);
                } else {
                    MediaReply.badRequest(e.response(),
                            "不支持 " + sub.getFormat() + " → " + requested + " 转换（原格式下发请用默认）");
                }
                return;
            }
        }
        byte[] bytes = readObject(e, c, sub);
        if (bytes == null) {
            return;
        }
        MediaReply.raw(e.response(), 200, contentTypeFor(sub.getFormat()), bytes);
    }

    /** 改名/语言标注（body 出现的键才更新；显式 null=清空；归属者/admin）。 */
    private static void update(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.requireWritable(e, c, id) == null) {
            return;
        }
        String subId = e.request().pathVar("subId");
        MediaSubtitle sub = findSubOfItem(e, c, id, subId);
        if (sub == null) {
            return;
        }
        Map<String, Object> body = PlayerSupport.readJson(e);
        String label = body.containsKey("label") ? PlayerSupport.text(body.get("label")) : sub.getLabel();
        String lang = body.containsKey("lang") ? PlayerSupport.text(body.get("lang")) : sub.getLang();
        c.data().mapper(MediaSubtitleMapper.class).updateMeta(subId, label, lang);
        MediaReply.json(e.response(), c.data().mapper(MediaSubtitleMapper.class).findById(subId));
    }

    /** 删除字幕（行 + S3 对象；对象删除失败仅记日志——行已删，孤儿对象无害；归属者/admin）。 */
    private static void remove(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.requireWritable(e, c, id) == null) {
            return;
        }
        String subId = e.request().pathVar("subId");
        MediaSubtitle sub = findSubOfItem(e, c, id, subId);
        if (sub == null) {
            return;
        }
        c.data().mapper(MediaSubtitleMapper.class).deleteById(subId);
        // 级联清理指向该字幕的偏好（防悬挂引用；同 MediaAudioEndpoints.remove 口径）
        c.data().mapper(MediaSubtitlePrefMapper.class).deleteBySubtitle(subId);
        try {
            c.storage().delete(sub.getObjectKey());
        } catch (RuntimeException failure) {
            LOG.warn("字幕对象删除失败（行已删，孤儿对象待清理） key={} detail={}", sub.getObjectKey(), failure.getMessage());
        }
        MediaReply.noContent(e.response());
    }

    /**
     * 读字幕偏好（用户×条目；媒体域批）。悬挂引用诚实置 null（偏好指向的字幕已删/跨条目 → 不返回不存在 id，
     * 同 MediaAudioEndpoints.resolveSelected 口径）。
     */
    private static void prefGet(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.findItem(e, c, id) == null) {
            return;
        }
        MediaSubtitlePref pref = c.data().mapper(MediaSubtitlePrefMapper.class)
                .findByUserItem(PlayerSupport.userId(e, c.auth()), id);
        String selected = null;
        if (pref != null && pref.getSubtitleId() != null) {
            MediaSubtitle sub = c.data().mapper(MediaSubtitleMapper.class).findById(pref.getSubtitleId());
            if (sub != null && id.equals(sub.getItemId())) {
                selected = pref.getSubtitleId();
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("item_id", id);
        out.put("selected", selected);
        MediaReply.json(e.response(), out);
    }

    /** 设置/清除字幕偏好（用户级，任意已认证用户可设自己的；subtitle_id 缺失/null/空白 → 清除；跨条目引用 → 400）。 */
    private static void prefPut(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.findItem(e, c, id) == null) {
            return;
        }
        Map<String, Object> body = PlayerSupport.readJson(e);
        String subtitleId = body.get("subtitle_id") == null ? null : PlayerSupport.text(body.get("subtitle_id"));
        MediaSubtitlePrefMapper prefs = c.data().mapper(MediaSubtitlePrefMapper.class);
        String userId = PlayerSupport.userId(e, c.auth());
        String selected;
        if (subtitleId == null || subtitleId.isBlank()) {
            prefs.delete(userId, id);
            selected = null;
        } else {
            MediaSubtitle sub = c.data().mapper(MediaSubtitleMapper.class).findById(subtitleId);
            if (sub == null || !id.equals(sub.getItemId())) {
                MediaReply.badRequest(e.response(), "字幕不存在或不属于该条目: " + subtitleId);
                return;
            }
            prefs.upsert(userId, id, subtitleId);
            selected = subtitleId;
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("item_id", id);
        out.put("selected", selected);
        MediaReply.json(e.response(), out);
    }

    // ---------------------------------------------------------------- 内部助手

    private static void serveConvertedVtt(HttpExchange e, MediaEndpoints.Ctx c, MediaSubtitle sub) {
        byte[] bytes;
        try {
            bytes = c.storage().readRange(sub.getObjectKey(), null);
        } catch (IOException failure) {
            storageFailure(e, sub);
            return;
        }
        String text;
        try {
            text = SubtitleConverter.decode(bytes);
        } catch (IllegalArgumentException encoding) {
            MediaReply.badRequest(e.response(), encoding.getMessage());
            return;
        }
        byte[] vtt = SubtitleConverter.srtToVtt(text).getBytes(StandardCharsets.UTF_8);
        MediaReply.raw(e.response(), 200, "text/vtt; charset=utf-8", vtt);
    }

    /** 读字幕对象；失败写 503 并返回 null。 */
    private static byte[] readObject(HttpExchange e, MediaEndpoints.Ctx c, MediaSubtitle sub) {
        try {
            return c.storage().readRange(sub.getObjectKey(), null);
        } catch (IOException failure) {
            storageFailure(e, sub);
            return null;
        }
    }

    private static void storageFailure(HttpExchange e, MediaSubtitle sub) {
        LOG.warn("字幕对象读取失败 key={} detail={}", sub.getObjectKey(), "storage unreadable");
        MediaReply.serviceUnavailable(e.response(), "storage_error", "字幕内容读取失败");
    }

    /** 子资源定位：字幕必须属于路径条目（跨条目 id 探测 → 404，不泄露存在性）。 */
    private static MediaSubtitle findSubOfItem(HttpExchange e, MediaEndpoints.Ctx c, String itemId, String subId) {
        MediaSubtitle sub = c.data().mapper(MediaSubtitleMapper.class).findById(subId);
        if (sub == null || !itemId.equals(sub.getItemId())) {
            MediaReply.notFound(e.response(), "字幕不存在");
            return null;
        }
        return sub;
    }

    private static String normalizeFormat(String raw) {
        if (raw == null) {
            return null;
        }
        String normalized = raw.trim().toLowerCase(Locale.ROOT);
        return SubtitleConverter.isSupported(normalized) ? normalized : null;
    }

    private static String extensionOf(String objectKey) {
        if (objectKey == null) {
            return null;
        }
        int dot = objectKey.lastIndexOf('.');
        int slash = objectKey.lastIndexOf('/');
        if (dot <= slash) {
            return null;
        }
        return objectKey.substring(dot + 1).toLowerCase(Locale.ROOT);
    }

    static String contentTypeFor(String format) {
        return SubtitleConverter.FORMAT_VTT.equals(format) ? "text/vtt; charset=utf-8"
                : "text/plain; charset=utf-8";
    }
}
