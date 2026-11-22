package com.bb_docs.hermitix.server.api.http;

import org.junit.jupiter.api.Test;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** query 解析：按 UTF-8 解码 %XX（客户端按字节编码中文标题/对象键后入库，此前未解码成乱码） */
class HttpRequestTest {

    private HttpRequest req(String query) {
        return new HttpRequest("GET", "/", query, Map.of(), Map.of(), new byte[0]);
    }

    @Test
    void queryParamsDecodePercentEncodedUtf8() {
        HttpRequest req = req("title=%E7%94%B5%E5%BD%B1%E7%8C%AB&object_key=media%2F1-%E9%98%BF%E5%87%A1%E8%BE%BE.mp4");
        assertEquals("电影猫", req.queryParams().get("title"), "中文标题应解码");
        assertEquals("media/1-阿凡达.mp4", req.queryParams().get("object_key"), "对象键应解码");
    }

    @Test
    void queryParamsDecodePlusAsSpaceAndKeepLiteralPlusWhenEncoded() {
        HttpRequest req = req("a=x%20y&b=x%2By&c=x+y");
        assertEquals("x y", req.queryParams().get("a"), "%20 解码为空格");
        assertEquals("x+y", req.queryParams().get("b"), "%2B 解码为字面加号");
        assertEquals("x y", req.queryParams().get("c"), "字面 + 按表单语义转空格");
    }

    @Test
    void queryParamsHandleFlagAndMalformedGracefully() {
        HttpRequest req = req("flag&title=%E7%94%B5%E5%BD%B1&bad=%ZZ%2");
        assertEquals("", req.queryParams().get("flag"), "无值键映射为空串");
        assertEquals("电影", req.queryParams().get("title"));
        assertEquals("%ZZ%2", req.queryParams().get("bad"), "非法序列原样保留不抛异常");
        assertFalse(req.queryParams().containsKey(""));
    }

    @Test
    void emptyQueryYieldsEmptyMap() {
        assertTrue(req(null).queryParams().isEmpty());
        assertTrue(req("").queryParams().isEmpty());
    }
}
