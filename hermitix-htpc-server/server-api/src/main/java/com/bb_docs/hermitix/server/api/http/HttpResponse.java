package com.bb_docs.hermitix.server.api.http;

import java.util.Map;

/** 响应写入抽象：插件只写 DTO/字节，不接触 Netty。 */
public interface HttpResponse {

    /** JSON 响应（信封由宿主统一叠加；此处 data 部分）。 */
    void json(int status, Object body);

    /** 原始内容响应（下载/流/Range 场景，Host 透传状态与头）。 */
    void raw(int status, String contentType, byte[] body);

    void noContent();

    /** 原始内容响应且允许追加头（如 Content-Range、Accept-Ranges、ETag）。 */
    default void raw(int status, String contentType, byte[] body, Map<String, String> extraHeaders) {
        raw(status, contentType, body);
    }
}
