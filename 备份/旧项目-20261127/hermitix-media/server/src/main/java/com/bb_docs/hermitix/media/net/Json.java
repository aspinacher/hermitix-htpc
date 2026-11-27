package com.bb_docs.hermitix.media.net;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;

/** 共享 JSON 序列化器 */
public final class Json {

    /**
     * 显式注册 JavaTimeModule 而非依赖 SPI 自动发现：
     * 打包成 shaded jar 或类路径顺序变化时，findAndRegisterModules 可能发现不到模块，
     * 导致 LocalDateTime 序列化成 [2026,11,16,12,30] 数组（客户端解析失败）。
     */
    public static final ObjectMapper MAPPER = new ObjectMapper()
            .registerModule(new JavaTimeModule())
            .disable(SerializationFeature.WRITE_DATES_AS_TIMESTAMPS);

    private Json() {
    }

    public static String write(Object o) {
        try {
            return MAPPER.writeValueAsString(o);
        } catch (Exception e) {
            throw new IllegalStateException("JSON 序列化失败: " + e.getMessage(), e);
        }
    }

    public static byte[] bytes(Object o) {
        return write(o).getBytes(java.nio.charset.StandardCharsets.UTF_8);
    }

    public static <T> T read(byte[] body, Class<T> type) {
        try {
            if (body == null || body.length == 0) {
                return null;
            }
            return MAPPER.readValue(body, type);
        } catch (Exception e) {
            throw new IllegalArgumentException("请求体不是合法 JSON: " + e.getMessage(), e);
        }
    }

    public static com.fasterxml.jackson.databind.JsonNode tree(byte[] body) {
        try {
            if (body == null || body.length == 0) {
                return null;
            }
            return MAPPER.readTree(body);
        } catch (Exception e) {
            throw new IllegalArgumentException("请求体不是合法 JSON: " + e.getMessage());
        }
    }
}