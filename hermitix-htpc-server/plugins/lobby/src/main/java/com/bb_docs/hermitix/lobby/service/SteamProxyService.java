package com.bb_docs.hermitix.lobby.service;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Steam 代理（FP-L08）：GET /api/steam/appdetails/{appid} 转发 Steam Store API。
 * <p>服务端出网、客户端不入公网；超时/失败统一转 ApiException（宿主转错误信封），不抛原始栈。
 */
public final class SteamProxyService implements SteamAppDetailsProvider {

    private static final ObjectMapper JSON = new ObjectMapper();
    private static final String URL_TEMPLATE = "https://store.steampowered.com/api/appdetails?appids=%s&l=schinese";
    private static final HttpClient CLIENT = HttpClient.newBuilder()
            .connectTimeout(Duration.ofSeconds(5))
            .build();

    @Override
    public Map<String, Object> appDetails(String appId) {
        if (appId == null || !appId.matches("\\d{1,10}")) {
            throw new IllegalArgumentException("appid 必须为数字");
        }
        HttpRequest request = HttpRequest.newBuilder(URI.create(URL_TEMPLATE.formatted(appId)))
                .timeout(Duration.ofSeconds(8))
                .header("Accept", "application/json")
                .GET()
                .build();
        try {
            HttpResponse<String> response = CLIENT.send(request, HttpResponse.BodyHandlers.ofString());
            if (response.statusCode() != 200) {
                throw new java.io.IOException("Steam 返回 " + response.statusCode());
            }
            JsonNode root = JSON.readTree(response.body());
            JsonNode node = root.path(appId);
            if (!node.path("success").asBoolean(false)) {
                throw new java.io.IOException("Steam 未找到 appid=" + appId);
            }
            JsonNode data = node.path("data");
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("appId", appId);
            out.put("name", data.path("name").asText(null));
            out.put("shortDescription", data.path("short_description").asText(null));
            out.put("headerImage", data.path("header_image").asText(null));
            out.put("releaseDate", data.path("release_date").path("date").asText(null));
            out.put("developers", JSON.convertValue(data.path("developers"), Object.class));
            out.put("publishers", JSON.convertValue(data.path("publishers"), Object.class));
            return out;
        } catch (InterruptedException failure) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("Steam 代理被中断", failure);
        } catch (Exception failure) {
            throw new IllegalStateException("Steam 代理失败（appid=" + appId + "）: " + failure.getMessage(), failure);
        }
    }
}
