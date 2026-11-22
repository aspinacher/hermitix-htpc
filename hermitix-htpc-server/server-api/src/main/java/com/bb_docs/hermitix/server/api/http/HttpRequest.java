package com.bb_docs.hermitix.server.api.http;

import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;

/** 与传输无关的请求视图（宿主把 Netty FullHttpRequest 适配为它）。 */
public record HttpRequest(
        String method,
        String path,
        String query,
        Map<String, String> headers,
        Map<String, String> pathVars,
        byte[] body) {

    public HttpRequest {
        headers = headers == null ? Map.of() : Collections.unmodifiableMap(headers);
        pathVars = pathVars == null ? Map.of() : Collections.unmodifiableMap(pathVars);
        body = body == null ? new byte[0] : body;
    }

    /** 大小写不敏感取头（Netty 侧按小写归一，防御插件直构 mixed-case）。 */
    public String header(String name) {
        if (name == null) {
            return null;
        }
        String direct = headers.get(name);
        if (direct != null) {
            return direct;
        }
        return headers.get(name.toLowerCase(java.util.Locale.ROOT));
    }

    public String pathVar(String name) {
        return pathVars.get(name);
    }

    public String bodyText() {
        return new String(body, StandardCharsets.UTF_8);
    }

    /** query 字符串拆为 map：按 UTF-8 解码 %XX（客户端按字节编码；键值统一解码，非法序列原样保留）。 */
    public Map<String, String> queryParams() {
        Map<String, String> out = new LinkedHashMap<>();
        if (query == null || query.isEmpty()) {
            return out;
        }
        for (String kv : query.split("&")) {
            int i = kv.indexOf('=');
            if (i > 0) {
                out.put(decode(kv.substring(0, i)), decode(kv.substring(i + 1)));
            } else {
                out.put(decode(kv), "");
            }
        }
        return out;
    }

    /** %XX 按 UTF-8 解码；URLDecoder 会把字面 '+' 转空格（表单语义，客户端对 '+' 编码为 %2B 不受影响）；非法序列原样返回 */
    private static String decode(String raw) {
        try {
            return java.net.URLDecoder.decode(raw, java.nio.charset.StandardCharsets.UTF_8);
        } catch (IllegalArgumentException malformed) {
            return raw;
        }
    }
}
