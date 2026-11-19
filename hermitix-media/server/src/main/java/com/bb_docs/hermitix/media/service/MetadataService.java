package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.config.AppConfig;
import com.bb_docs.hermitix.media.model.MediaMetadata;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.net.URI;
import java.net.URLEncoder;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.time.format.DateTimeParseException;
import java.util.Optional;

/**
 * 元数据采集服务：调用 TMDB 公共 API 拉取影片资料（简介、海报、演员、评分等）。
 */
public final class MetadataService {

    private static final Logger log = LoggerFactory.getLogger(MetadataService.class);
    private static final String IMAGE_BASE = "https://image.tmdb.org/t/p/w500";

    private final AppConfig cfg;
    private final HttpClient http = HttpClient.newBuilder()
            .followRedirects(HttpClient.Redirect.NORMAL)
            .build();
    private final ObjectMapper mapper = new ObjectMapper();

    public MetadataService(AppConfig cfg) {
        this.cfg = cfg;
    }

    public boolean configured() {
        return !cfg.tmdbApiKey().isBlank();
    }

    /**
     * 按标题（可带年份）搜索 TMDB。
     *
     * @return 命中最高分结果转换为 MediaMetadata；未配置 key 或无结果返回 empty
     */
    public Optional<MediaMetadata> search(String title, Integer year) {
        if (title == null || title.isBlank() || !configured()) {
            return Optional.empty();
        }
        try {
            StringBuilder url = new StringBuilder(cfg.tmdbBaseUrl())
                    .append("/search/movie?api_key=").append(encode(cfg.tmdbApiKey()))
                    .append("&query=").append(encode(title))
                    .append("&include_adult=false");
            if (year != null) {
                url.append("&year=").append(year);
            }
            HttpRequest req = HttpRequest.newBuilder(URI.create(url.toString())).GET().build();
            HttpResponse<String> resp = http.send(req, HttpResponse.BodyHandlers.ofString());
            if (resp.statusCode() != 200) {
                log.warn("TMDB 搜索失败 status={} title={}", resp.statusCode(), title);
                return Optional.empty();
            }
            JsonNode root = mapper.readTree(resp.body());
            JsonNode results = root.path("results");
            if (!results.isArray() || results.isEmpty()) {
                return Optional.empty();
            }
            return Optional.of(toMetadata(results.get(0)));
        } catch (Exception e) {
            log.warn("TMDB 搜索异常 title={} : {}", title, e.toString());
            return Optional.empty();
        }
    }

    private MediaMetadata toMetadata(JsonNode n) {
        MediaMetadata m = new MediaMetadata();
        m.setTmdbId(n.path("id").isNumber() ? n.path("id").asLong() : null);
        m.setTitleEn(text(n, "title", "original_title"));
        m.setTitleCn(text(n, "title", null));
        m.setOverview(n.path("overview").asText(null));
        m.setReleaseDate(n.path("release_date").asText(null));
        m.setRating(n.path("vote_average").isNumber() ? n.path("vote_average").asDouble() : null);
        String poster = n.path("poster_path").asText(null);
        m.setPosterUrl(poster != null ? IMAGE_BASE + poster : null);
        String backdrop = n.path("backdrop_path").asText(null);
        m.setBackdropUrl(backdrop != null ? IMAGE_BASE + backdrop : null);
        JsonNode genres = n.path("genre_ids");
        if (genres.isArray()) {
            StringBuilder sb = new StringBuilder();
            genres.forEach(g -> {
                if (sb.length() > 0) sb.append(',');
                sb.append(g.asText());
            });
            m.setGenres(sb.toString());
        }
        m.setUpdatedAt(LocalDateTime.now());
        return m;
    }

    private String text(JsonNode n, String primary, String fallback) {
        if (n.hasNonNull(primary)) {
            return n.get(primary).asText();
        }
        if (fallback != null && n.hasNonNull(fallback)) {
            return n.get(fallback).asText();
        }
        return null;
    }

    private String encode(String s) {
        return URLEncoder.encode(s, StandardCharsets.UTF_8);
    }

    public static boolean looksLikeYear(String s) {
        if (s == null || s.length() != 4) {
            return false;
        }
        try {
            int y = Integer.parseInt(s);
            return y >= 1900 && y <= 2100;
        } catch (DateTimeParseException | NumberFormatException e) {
            return false;
        }
    }
}