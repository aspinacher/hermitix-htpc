package com.bb_docs.hermitix.server.api.http;

import com.fasterxml.jackson.annotation.JsonInclude;

/** 统一响应信封（宿主写出前统一注入 traceId，见 01 §2.5）。 */
@JsonInclude(JsonInclude.Include.NON_NULL)
public record Envelope(String code, String message, Object data, String traceId) {

    public static Envelope ok(Object data, String traceId) {
        return new Envelope("ok", null, data, traceId);
    }

    public static Envelope error(ErrorCode code, String message, String traceId) {
        return new Envelope(code.name(), message, null, traceId);
    }
}
