package com.bb_docs.hermitix.server.http;

import com.fasterxml.jackson.databind.JsonNode;

/// 轻量 JSON 节点包装（payload 解析）。
public final class Json2 {
    private final JsonNode node;

    private Json2(JsonNode node) { this.node = node; }

    public static Json2 parse(String text) {
        try {
            return new Json2(Json.MAPPER.readTree(text == null ? "{}" : text));
        } catch (Exception e) {
            return new Json2(Json.MAPPER.createObjectNode());
        }
    }

    public com.fasterxml.jackson.databind.JsonNode raw() { return node; }

    public String str(String field) {
        var n = node.get(field);
        return n == null || n.isNull() ? null : n.asText();
    }

    /// 数值字段（rating 等）：数字直取，字符串尝试解析，缺失/非法 → null。
    public Double num(String field) {
        var n = node.get(field);
        if (n == null || n.isNull()) return null;
        if (n.isNumber()) return n.doubleValue();
        if (n.isTextual()) {
            try {
                return Double.parseDouble(n.asText());
            } catch (NumberFormatException e) {
                return null;
            }
        }
        return null;
    }
}