package com.bb_docs.hermitix.media.net;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.util.LinkedHashMap;
import java.util.Map;

/** 统一的 HTTP 响应描述：完整响应或流式响应 */
public final class Reply {

    private final int status;
    private final byte[] body;
    private final String contentType;
    private final Map<String, String> headers;
    private final StreamSource stream;
    private final boolean headOnly;

    private Reply(int status, byte[] body, String contentType, Map<String, String> headers,
                  StreamSource stream, boolean headOnly) {
        this.status = status;
        this.body = body;
        this.contentType = contentType;
        this.headers = headers;
        this.stream = stream;
        this.headOnly = headOnly;
    }

    public static Reply json(int status, Object obj) {
        return new Reply(status, Json.bytes(obj), "application/json; charset=utf-8", Map.of(), null, false);
    }

    public static Reply json(Object obj) {
        return json(200, obj);
    }

    public static Reply created(Object obj) {
        return json(201, obj);
    }

    public static Reply error(int status, String code, String message) {
        return json(status, Map.of("code", code, "message", message));
    }

    /** HTML 页面（内置 Web 播放页） */
    public static Reply html(byte[] html) {
        return new Reply(200, html, "text/html; charset=utf-8", Map.of(), null, false);
    }

    /** 静态 JS 资源（内置 hls.js 等），带长缓存头 */
    public static Reply js(byte[] body) {
        Map<String, String> h = new LinkedHashMap<>();
        h.put("Cache-Control", "public, max-age=86400");
        return new Reply(200, body, "application/javascript; charset=utf-8", h, null, false);
    }

    public static Reply notFound() {
        return error(404, "not_found", "资源不存在");
    }

    public static Reply badRequest(String message) {
        return error(400, "bad_request", message);
    }

    public static Reply conflict(String message) {
        return error(409, "conflict", message);
    }

    /** 空响应（如 DELETE 成功） */
    public static Reply empty(int status) {
        return new Reply(status, new byte[0], "application/json; charset=utf-8", Map.of(), null, false);
    }

    /** 流式响应（视频 Range 播放） */
    public static Reply stream(int status, Map<String, String> headers, StreamSource source) {
        return new Reply(status, null, "application/octet-stream", headers, source, false);
    }

    /** Range 无法满足（播放器 seek 越界时返回，带 Content-Range 标明真实大小） */
    public static Reply rangeNotSatisfiable(long size) {
        Map<String, String> h = new LinkedHashMap<>();
        h.put("Accept-Ranges", "bytes");
        h.put("Content-Range", "bytes */" + size);
        return new Reply(416, null, "application/octet-stream", h, null, false);
    }

    /** 仅返回响应头（HEAD 请求 / 探测文件信息），Content-Length 由 handler 取 length 写入 */
    public static Reply headersOnly(int status, Map<String, String> headers, long length) {
        StreamSource empty = () -> new OpenedStream(new ByteArrayInputStream(new byte[0]), headers, length);
        return new Reply(status, null, "application/octet-stream", headers, empty, true);
    }

    public int status() { return status; }
    public byte[] body() { return body; }
    public String contentType() { return contentType; }
    public Map<String, String> headers() { return headers; }
    public StreamSource stream() { return stream; }
    public boolean headOnly() { return headOnly; }

    /** 流数据源：在 IO 线程打开，避免阻塞 Netty 事件循环 */
    public interface StreamSource {
        OpenedStream open() throws Exception;
    }

    /** 打开后的流：输入流 + 响应头 + 内容长度 */
    public record OpenedStream(InputStream in, Map<String, String> headers, long length) {
    }
}