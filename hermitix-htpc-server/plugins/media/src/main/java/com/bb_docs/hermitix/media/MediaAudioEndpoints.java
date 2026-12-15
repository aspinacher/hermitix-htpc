package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaAudioPrefMapper;
import com.bb_docs.hermitix.media.mapper.MediaAudioTrackMapper;
import com.bb_docs.hermitix.media.model.MediaAudioPref;
import com.bb_docs.hermitix.media.model.MediaAudioTrack;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.net.MediaReply;
import com.bb_docs.hermitix.media.service.AuthFlow;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * MED-14 音轨/声道切换（服务端数据面）：多音轨条目的音轨清单、登记/改名/删除、用户级选择偏好。
 *
 * <p>Web 端多音轨播放实现路径（本批只做数据面，播放侧在后续批次）：
 * <ul>
 *   <li>路径 A（转码派生）：转码任务加 {@code -map 0:a:<n>} 派生单音轨产物（media 已有 ffmpeg 转码链，改动最小）；</li>
 *   <li>路径 B（客户端选轨）：播放器直接从容器读多音轨（mpv/VLC 原生支持；Web MSE 需 fmp4 remux，成本高）；</li>
 *   <li>本表 + 选择偏好为两条路径的共同数据源（清单/语言/默认轨标记来自 media_audio_track）。</li>
 * </ul>
 * 容器探测自动登记音轨（source=probe）为本批范围外（避免动 MediaProbeService 的 ffprobe 参数影响既有探测契约）。
 */
final class MediaAudioEndpoints {

    private MediaAudioEndpoints() {
    }

    static void register(Router router, MediaEndpoints.Ctx c) {
        Middleware guard = AuthFlow.guard(c.auth());
        router.get("/api/media/{id}/audio-tracks", guard, e -> list(e, c));
        router.post("/api/media/{id}/audio-tracks", guard, e -> add(e, c));
        // 静态段 selection 必须先于 {trackId} 变量段注册（宿主 first-match-wins）
        router.put("/api/media/{id}/audio-tracks/selection", guard, e -> select(e, c));
        router.put("/api/media/{id}/audio-tracks/{trackId}", guard, e -> update(e, c));
        router.delete("/api/media/{id}/audio-tracks/{trackId}", guard, e -> remove(e, c));
    }

    /** 音轨清单 + 当前用户选择（平铺对象：{item_id, tracks[], selected}；selected 为悬挂引用时置 null——诚实留空）。 */
    private static void list(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.findItem(e, c, id) == null) {
            return;
        }
        List<MediaAudioTrack> tracks = c.data().mapper(MediaAudioTrackMapper.class).listByItem(id);
        MediaAudioPref pref = c.data().mapper(MediaAudioPrefMapper.class)
                .findByUserItem(PlayerSupport.userId(e, c.auth()), id);
        String selected = resolveSelected(pref, tracks);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("item_id", id);
        out.put("tracks", tracks);
        out.put("selected", selected);
        MediaReply.json(e.response(), out);
    }

    /** 登记音轨（归属者/admin；track_index/channels 可选但须为非负整数）。 */
    private static void add(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        MediaItem item = PlayerSupport.requireWritable(e, c, id);
        if (item == null) {
            return;
        }
        Map<String, Object> body = PlayerSupport.readJson(e);
        // 先整体校验可选整数（缺失/null 合法；负数/非法 → 400），再解析
        for (String field : List.of("track_index", "channels")) {
            Object raw = body.get(field);
            if (raw != null) {
                Integer value = PlayerSupport.integer(raw);
                if (value == null || value < 0) {
                    MediaReply.badRequest(e.response(), field + " 须为非负整数");
                    return;
                }
            }
        }
        Integer trackIndex = PlayerSupport.integer(body.get("track_index"));
        Integer channels = PlayerSupport.integer(body.get("channels"));
        MediaAudioTrack track = new MediaAudioTrack();
        track.setId(UUID.randomUUID().toString());
        track.setItemId(id);
        track.setTrackIndex(trackIndex);
        track.setCodec(PlayerSupport.text(body.get("codec")));
        track.setLanguage(PlayerSupport.text(body.get("language")));
        track.setLabel(PlayerSupport.text(body.get("label")));
        track.setChannels(channels);
        track.setIsDefault(Boolean.TRUE.equals(body.get("is_default")));
        track.setSource("manual");
        MediaAudioTrackMapper mapper = c.data().mapper(MediaAudioTrackMapper.class);
        mapper.insert(track);
        MediaReply.json(e.response(), 201, mapper.findById(track.getId()));
    }

    /** 更新音轨展示元数据（label/is_default；body 出现的键才更新；归属者/admin）。 */
    private static void update(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.requireWritable(e, c, id) == null) {
            return;
        }
        String trackId = e.request().pathVar("trackId");
        MediaAudioTrack track = findTrackOfItem(e, c, id, trackId);
        if (track == null) {
            return;
        }
        Map<String, Object> body = PlayerSupport.readJson(e);
        String label = body.containsKey("label") ? PlayerSupport.text(body.get("label")) : track.getLabel();
        Boolean isDefault = body.containsKey("is_default")
                ? Boolean.valueOf(String.valueOf(body.get("is_default"))) : track.getIsDefault();
        c.data().mapper(MediaAudioTrackMapper.class).updateMeta(trackId, label, isDefault);
        MediaReply.json(e.response(), c.data().mapper(MediaAudioTrackMapper.class).findById(trackId));
    }

    /** 删除音轨登记（级联清理指向它的选择偏好；归属者/admin）。 */
    private static void remove(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.requireWritable(e, c, id) == null) {
            return;
        }
        String trackId = e.request().pathVar("trackId");
        if (findTrackOfItem(e, c, id, trackId) == null) {
            return;
        }
        c.data().mapper(MediaAudioPrefMapper.class).deleteByTrack(trackId);
        c.data().mapper(MediaAudioTrackMapper.class).deleteById(trackId);
        MediaReply.noContent(e.response());
    }

    /** 选择音轨（用户级偏好，任意已认证用户可设自己的；track_id=null → 清除选择）。 */
    private static void select(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.findItem(e, c, id) == null) {
            return;
        }
        Map<String, Object> body = PlayerSupport.readJson(e);
        String trackId = body.get("track_id") == null ? null : PlayerSupport.text(body.get("track_id"));
        MediaAudioPrefMapper prefs = c.data().mapper(MediaAudioPrefMapper.class);
        String userId = PlayerSupport.userId(e, c.auth());
        String selected;
        if (trackId == null || trackId.isBlank()) {
            prefs.delete(userId, id);
            selected = null;
        } else {
            MediaAudioTrack track = c.data().mapper(MediaAudioTrackMapper.class).findById(trackId);
            if (track == null || !id.equals(track.getItemId())) {
                MediaReply.badRequest(e.response(), "音轨不存在或不属于该条目: " + trackId);
                return;
            }
            prefs.upsert(userId, id, trackId);
            selected = trackId;
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("item_id", id);
        out.put("selected", selected);
        MediaReply.json(e.response(), out);
    }

    // ---------------------------------------------------------------- 内部助手

    /** 选择偏好解析：偏好指向的音轨已删除（悬挂引用）→ null（诚实留空，禁返回不存在 id）。 */
    private static String resolveSelected(MediaAudioPref pref, List<MediaAudioTrack> tracks) {
        if (pref == null || pref.getTrackId() == null) {
            return null;
        }
        String trackId = pref.getTrackId();
        boolean dangling = tracks.stream().noneMatch(track -> track.getId().equals(trackId));
        return dangling ? null : trackId;
    }

    /** 音轨定位：必须属于路径条目（跨条目探测 → 404）。 */
    private static MediaAudioTrack findTrackOfItem(HttpExchange e, MediaEndpoints.Ctx c, String itemId, String trackId) {
        MediaAudioTrack track = c.data().mapper(MediaAudioTrackMapper.class).findById(trackId);
        if (track == null || !itemId.equals(track.getItemId())) {
            MediaReply.notFound(e.response(), "音轨不存在");
            return null;
        }
        return track;
    }
}