package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.MusicMetadataMapper;
import com.bb_docs.hermitix.music.model.EntityLinkStats;
import com.bb_docs.hermitix.music.model.TrackFieldStats;
import com.bb_docs.hermitix.music.service.MusicEnrichService;
import com.bb_docs.hermitix.music.service.MusicGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * MUS-02 元数据刮削完整率端点（FM-MUS-02「扫描后曲目/专辑/艺人完整率 ≥95%（抽检）」的度量与补全面）。
 *
 * <p>契约口径：
 * <ul>
 *   <li>GET /api/music/metadata/stats：请求者可见集的字段填充统计（SEC-02 口径：曲目 user_id 直滤，
 *       艺术家/专辑经 music_track EXISTS 派生）。headlineRate=曲目核心字段完整率
 *       （title+专辑归属+艺术家归属+format，扫描链确定性供给）；duration 单列（T-MUS-08 增强项，
 *       不计入核心完整率——客户端直链解析兜底为已接受口径）；rate 保留 4 位小数；
 *   <li>POST /api/music/metadata/enrich：duration 补全路由（T-MUS-08「服务端补解析为增强项」），
 *       只处理可见且 duration IS NULL 的曲目，已有值不覆盖；body {"limit": n} 可缺省（缺省 20，
 *       闭集 1..100，越界 400 显式拒——运维端点不静默改参）；批量有界——扫描链不内联探测（保持扫描轻快）；
 *   <li>静态段路由（metadata/*），与 /api/music/tracks/{id} 动态段族无模板重叠；仍按路由顺序纪律
 *       先于 MusicEndpoints 注册（MusicPlugin.start 装配序）；
 *   <li>权限对齐 music 口径：MusicGuard 401；统计/补全一律请求者可见集，无跨用户面（music 契约表无 403）。
 * </ul>
 */
final class MusicMetadataEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();
    static final int ENRICH_DEFAULT_LIMIT = 20;
    static final int ENRICH_MAX_LIMIT = 100;

    private MusicMetadataEndpoints() {
    }

    static void register(Router router, MusicEndpoints.Ctx c, MusicEnrichService enrich) {
        Middleware guard = MusicGuard.guard(c.auth());
        router.get("/api/music/metadata/stats", guard, e -> stats(e, c));
        router.post("/api/music/metadata/enrich", guard, e -> enrichTracks(e, c, enrich));
    }

    // ---------- 完整率统计（FM-MUS-02 度量面） ----------

    private static void stats(HttpExchange e, MusicEndpoints.Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        MusicMetadataMapper meta = c.data().mapper(MusicMetadataMapper.class);
        TrackFieldStats tracks = meta.trackFieldStats(userId);
        EntityLinkStats artists = meta.artistStats(userId);
        EntityLinkStats albums = meta.albumStats(userId);

        long trackTotal = nz(tracks == null ? null : tracks.getTotal());
        Map<String, Object> fields = new LinkedHashMap<>();
        fields.put("title", field(trackTotal, tracks == null ? null : tracks.getTitleFilled()));
        fields.put("album", field(trackTotal, tracks == null ? null : tracks.getAlbumFilled()));
        fields.put("artist", field(trackTotal, tracks == null ? null : tracks.getArtistFilled()));
        fields.put("trackNo", field(trackTotal, tracks == null ? null : tracks.getTrackNoFilled()));
        fields.put("format", field(trackTotal, tracks == null ? null : tracks.getFormatFilled()));
        fields.put("fileSize", field(trackTotal, tracks == null ? null : tracks.getFileSizeFilled()));
        // duration=T-MUS-08 增强项：单列度量（enrich 补全进度），不计入 headlineRate
        fields.put("duration", field(trackTotal, tracks == null ? null : tracks.getDurationFilled()));

        Map<String, Object> trackView = new LinkedHashMap<>();
        trackView.put("total", trackTotal);
        trackView.put("fields", fields);
        trackView.put("coreFilled", nz(tracks == null ? null : tracks.getCoreFilled()));
        trackView.put("headlineRate", rate(trackTotal, tracks == null ? null : tracks.getCoreFilled()));

        Map<String, Object> artistView = new LinkedHashMap<>();
        artistView.put("total", nz(artists == null ? null : artists.getTotal()));
        artistView.put("nameFilled", nz(artists == null ? null : artists.getNameFilled()));
        artistView.put("rate", rate(nz(artists == null ? null : artists.getTotal()),
                artists == null ? null : artists.getCompleteFilled()));

        Map<String, Object> albumView = new LinkedHashMap<>();
        albumView.put("total", nz(albums == null ? null : albums.getTotal()));
        albumView.put("nameFilled", nz(albums == null ? null : albums.getNameFilled()));
        albumView.put("artistLinked", nz(albums == null ? null : albums.getParentLinked()));
        albumView.put("rate", rate(nz(albums == null ? null : albums.getTotal()),
                albums == null ? null : albums.getCompleteFilled()));

        Map<String, Object> out = new LinkedHashMap<>();
        out.put("tracks", trackView);
        out.put("artists", artistView);
        out.put("albums", albumView);
        e.response().json(200, out);
    }

    // ---------- duration 补全路由（T-MUS-08 增强项数据面） ----------

    private static void enrichTracks(HttpExchange e, MusicEndpoints.Ctx c, MusicEnrichService enrich) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        int limit = ENRICH_DEFAULT_LIMIT;
        String raw = e.request().bodyText();
        if (raw != null && !raw.isBlank()) {
            JsonNode node;
            try {
                node = JSON.readTree(raw);
            } catch (Exception failure) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
            }
            JsonNode value = node == null ? null : node.get("limit");
            if (value != null && !value.isNull()) {
                int parsed;
                if (value.isNumber()) {
                    parsed = value.asInt();
                } else if (value.isTextual()) {
                    try {
                        parsed = Integer.parseInt(value.asText().trim());
                    } catch (NumberFormatException failure) {
                        throw new ApiException(ErrorCode.BAD_REQUEST, "limit 必须为整数");
                    }
                } else {
                    throw new ApiException(ErrorCode.BAD_REQUEST, "limit 必须为整数");
                }
                if (parsed < 1 || parsed > ENRICH_MAX_LIMIT) {
                    throw new ApiException(ErrorCode.BAD_REQUEST,
                            "limit 越界: " + parsed + "（闭集 1-" + ENRICH_MAX_LIMIT + "）");
                }
                limit = parsed;
            }
        }
        MusicEnrichService.Result result = enrich.enrich(userId, limit);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("scanned", result.scanned());
        out.put("updated", result.updated());
        out.put("unsupported", result.unsupported());
        out.put("failed", result.failed());
        out.put("limit", limit);
        out.put("failures", result.failures().stream()
                .map(f -> {
                    Map<String, Object> item = new LinkedHashMap<String, Object>();
                    item.put("trackId", f.trackId());
                    item.put("reason", f.reason());
                    return item;
                }).toList());
        e.response().json(200, out);
    }

    // ---------- 工具 ----------

    private static Map<String, Object> field(long total, Long filled) {
        long n = nz(filled);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("filled", n);
        out.put("rate", rate(total, filled));
        return out;
    }

    private static double rate(long total, Long filled) {
        if (total <= 0) {
            return 0.0;
        }
        return Math.round((nz(filled) * 10000.0) / total) / 10000.0;
    }

    private static long nz(Long v) {
        return v == null ? 0L : v;
    }
}
