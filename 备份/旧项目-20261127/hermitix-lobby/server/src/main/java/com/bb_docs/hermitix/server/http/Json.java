package com.bb_docs.hermitix.server.http;

import com.fasterxml.jackson.databind.ObjectMapper;

/// Jackson 单例（线程安全）。
public final class Json {
    public static final ObjectMapper MAPPER = new ObjectMapper();

    private Json() {}

    public static String write(Object value) {
        try {
            return MAPPER.writeValueAsString(value);
        } catch (Exception e) {
            throw new IllegalStateException("json serialize failed", e);
        }
    }

    public static <T> T read(String body, Class<T> type) {
        try {
            return MAPPER.readValue(body, type);
        } catch (Exception e) {
            throw new IllegalArgumentException("json parse failed: " + e.getMessage());
        }
    }
}