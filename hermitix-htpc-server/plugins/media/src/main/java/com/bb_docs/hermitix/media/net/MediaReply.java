package com.bb_docs.hermitix.media.net;

import com.bb_docs.hermitix.server.api.http.HttpResponse;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * media 端点响应写出（04 §2.1 契约冻结：实体平铺 JSON、错误信封 {code,message}）。
 *
 * <p>宿主 HttpResponse.json() 会统一包裹 {code,message,data,traceId} 规范信封（新端点/控制台形态），
 * 与 Android/Rust 现役客户端消费的 media 平铺契约冲突；故 media 端点一律走 raw() 直出字节，
 * 自行序列化平铺实体与 {code,message} 错误，信封形态与旧 media 服务端逐字节一致。
 */
public final class MediaReply {

    private static final ObjectMapper JSON = new ObjectMapper()
            .registerModule(new JavaTimeModule())
            .disable(SerializationFeature.WRITE_DATES_AS_TIMESTAMPS);

    private MediaReply() {
    }

    /** 平铺实体 / 任意 data 对象（200） */
    public static void json(HttpResponse response, Object body) {
        write(response, 200, body);
    }

    /** 指定状态的平铺响应（201 创建等） */
    public static void json(HttpResponse response, int status, Object body) {
        write(response, status, body);
    }

    /** 204 空响应 */
    public static void noContent(HttpResponse response) {
        response.noContent();
    }

    /** 原始内容响应（下载/流/Range 场景，可附带 Content-Range/Accept-Ranges 等头） */
    public static void raw(HttpResponse response, int status, String contentType, byte[] body,
                           Map<String, String> extraHeaders) {
        response.raw(status, contentType, body, extraHeaders == null ? Map.of() : extraHeaders);
    }

    /** 原始内容响应（无附带头） */
    public static void raw(HttpResponse response, int status, String contentType, byte[] body) {
        response.raw(status, contentType, body);
    }

    /** 错误信封 {code,message}（media 契约码表：bad_request/unauthorized/not_found/conflict/...） */
    public static void error(HttpResponse response, int status, String code, String message) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("code", code);
        out.put("message", message);
        write(response, status, out);
    }

    public static void badRequest(HttpResponse response, String message) {
        error(response, 400, "bad_request", message);
    }

    public static void unauthorized(HttpResponse response, String message) {
        error(response, 401, "unauthorized", message);
    }

    public static void notFound(HttpResponse response, String message) {
        error(response, 404, "not_found", message);
    }

    public static void conflict(HttpResponse response, String message) {
        error(response, 409, "conflict", message);
    }

    /** 内容超过读取/响应上限（413；07 §3.4 P1-4 尺寸守卫，与宿主 PAYLOAD_TOO_LARGE 同义） */
    public static void payloadTooLarge(HttpResponse response, String message) {
        error(response, 413, "payload_too_large", message);
    }

    public static void serviceUnavailable(HttpResponse response, String code, String message) {
        error(response, 503, code, message);
    }

    private static void write(HttpResponse response, int status, Object body) {
        try {
            byte[] bytes = body instanceof byte[] bytesBody ? bytesBody : JSON.writeValueAsBytes(body);
            response.raw(status, "application/json; charset=utf-8", bytes);
        } catch (Exception e) {
            // ㊿+41轮：sec-baseline-audit #5——e.toString() 含异常类名与内部细节（可涉内部路径）；
            // 对外固定文案，细节只进服务端日志（禁外泄）。
            org.slf4j.LoggerFactory.getLogger(MediaReply.class)
                    .warn("响应序列化失败 status={} detail={}", status, e.toString());
            response.raw(500, "application/json; charset=utf-8", errorBytes("server_error", "响应序列化失败"));
        }
    }

    private static byte[] errorBytes(String code, String message) {
        try {
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("code", code);
            out.put("message", message);
            return JSON.writeValueAsBytes(out);
        } catch (Exception e) {
            return new byte[0];
        }
    }
}
