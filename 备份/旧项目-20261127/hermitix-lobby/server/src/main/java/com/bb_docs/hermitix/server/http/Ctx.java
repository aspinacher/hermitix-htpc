package com.bb_docs.hermitix.server.http;

import io.netty.handler.codec.http.FullHttpRequest;
import java.util.HashMap;
import java.util.Map;

/// 请求上下文：请求/响应 + 路径参数 + 属性 + 便捷响应方法。
public class Ctx {
    public final FullHttpRequest raw;
    public final String method;
    public final String path;
    public final String body;
    /// 原始请求体字节（二进制上传用；与 body 同源，字节保真）
    public final byte[] bodyBytes;
    public int status = 200;
    public boolean responded = false;

    private final Map<String, String> params = new HashMap<>();
    private final Map<String, Object> attrs = new HashMap<>();

    public Ctx(FullHttpRequest raw, String body) {
        this.raw = raw;
        this.method = raw.method().name();
        this.path = raw.uri().split("\\?")[0];
        this.body = body == null ? "" : body;
        var bb = new byte[raw.content().readableBytes()];
        raw.content().duplicate().readBytes(bb);
        this.bodyBytes = bb;
    }

    public String remoteAddress() {
        var addr = raw.headers().get("X-Real-IP");
        return addr != null ? addr : "local";
    }

    public String query(String name, String def) {
        var qs = raw.uri().split("\\?", 2);
        if (qs.length < 2) return def;
        for (var pair : qs[1].split("&")) {
            var kv = pair.split("=", 2);
            if (kv.length == 2 && kv[0].equals(name)) {
                return java.net.URLDecoder.decode(kv[1], java.nio.charset.StandardCharsets.UTF_8);
            }
        }
        return def;
    }

    public String method() { return method; }
    public String path() { return path; }

    public void param(String name, String value) { params.put(name, value); }
    public String param(String name) { return params.get(name); }
    

    public void attr(String name, Object value) { attrs.put(name, value); }
    @SuppressWarnings("unchecked")
    public <T> T attr(String name, Class<T> type) { return (T) attrs.get(name); }

    public void json(int status, Object payload) {
        this.status = status;
        this.responded = true;
        throw new ResponseSignal(status, Json.write(payload));
    }

    /// 单值请求头（Range 协商等）。
    public String header(String name) {
        var v = raw.headers().get(name);
        return v == null || v.isBlank() ? null : v;
    }

    /// 二进制响应（包制品下载等）：Body 直接写字节。
    public void binary(int status, byte[] data, String contentType) {
        binary(status, data, contentType, java.util.Map.of());
    }

    /// 带附加响应头（Content-Range 等）。
    public void binary(int status, byte[] data, String contentType, java.util.Map<String, String> extraHeaders) {
        this.status = status;
        this.responded = true;
        throw new BinarySignal(status, data, contentType, extraHeaders);
    }

    public void json(Object payload) { json(200, payload); }

    public void noContent() {
        this.status = 204;
        this.responded = true;
        throw new ResponseSignal(204, "");
    }

    public void fail(ApiException e) {
        this.status = e.getStatus();
        this.responded = true;
        throw new ResponseSignal(e.getStatus(), Json.write(Map.of("status", e.getStatus(), "code", e.getCode(), "message", e.getMessage())));
    }

    /// 响应信号：由 Netty pipeline 捕获写回。
    public static class ResponseSignal extends RuntimeException {
        public final int status;
        public final String payload;

        ResponseSignal(int status, String payload) {
            super("response");
            this.status = status;
            this.payload = payload;
        }
    }

    /// 二进制响应信号（包制品下载）。
    public static class BinarySignal extends RuntimeException {
        public final java.util.Map<String, String> extraHeaders;
        public final int status;
        public final byte[] data;
        public final String contentType;

        BinarySignal(int status, byte[] data, String contentType) {
            super("binary response");
            this.status = status;
            this.data = data;
            this.contentType = contentType;
            this.extraHeaders = java.util.Map.of();
        }

        public BinarySignal(int status, byte[] data, String contentType, java.util.Map<String, String> extraHeaders) {
            super("binary response");
            this.status = status;
            this.data = data;
            this.contentType = contentType;
            this.extraHeaders = extraHeaders;
        }
    }
}
