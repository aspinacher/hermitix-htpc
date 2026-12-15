package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

/** LRN-16/17 新端点共用 HTTP 工具（与 LearnEndpoints 私有工具同口径；LearnEndpoints 本体零改动）。 */
final class LearnHttpSupport {

    private static final ObjectMapper JSON = new ObjectMapper();

    private LearnHttpSupport() {
    }

    static JsonNode jsonBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空");
        }
        try {
            return JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    static void requireNonBlank(String value, String what) {
        if (value == null || value.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }
}
