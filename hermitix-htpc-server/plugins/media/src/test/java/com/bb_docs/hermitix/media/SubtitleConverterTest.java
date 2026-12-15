package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.SubtitleConverter;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** MED-13：SRT→VTT 纯函数转换 + 编码解码（UTF-8/GBK/显式失败）。 */
class SubtitleConverterTest {

    @Test
    @DisplayName("srt→vtt：加 WEBVTT 头、毫秒逗号改点、多 cue 保留")
    void srtToVttBasic() {
        String srt = "1\r\n00:00:01,000 --> 00:00:04,000\r\nHello\r\n\r\n"
                + "2\r\n00:01:02,345 --> 00:01:05,000\r\n世界\r\n";
        String vtt = SubtitleConverter.srtToVtt(srt);
        assertTrue(vtt.startsWith("WEBVTT\n\n"), "必须含 WEBVTT 头: " + vtt);
        assertTrue(vtt.contains("00:00:01.000 --> 00:00:04.000"), "时间点须转点分毫秒: " + vtt);
        assertTrue(vtt.contains("00:01:02.345"), "毫秒保留: " + vtt);
        assertTrue(vtt.contains("Hello") && vtt.contains("世界"), "cue 文本保留");
        assertFalse(vtt.contains("\r"), "CRLF 须归一为 LF");
    }

    @Test
    @DisplayName("srt→vtt：亚秒补足 3 位（,5→.500、,34→.340）")
    void srtToVttPadsFraction() {
        String vtt = SubtitleConverter.srtToVtt("00:00:01,5 --> 00:00:02,34\n文本\n");
        assertTrue(vtt.contains("00:00:01.500 --> 00:00:02.340"), "亚秒补位: " + vtt);
    }

    @Test
    @DisplayName("srt→vtt：BOM 去除；已含 WEBVTT 头不重复加（幂等友好）")
    void srtToVttBomAndIdempotentHeader() {
        String withBom = "\uFEFF1\n00:00:01,000 --> 00:00:02,000\n文本\n";
        String vtt = SubtitleConverter.srtToVtt(withBom);
        assertTrue(vtt.startsWith("WEBVTT\n"), "BOM 不得污染头: " + vtt);
        assertFalse(vtt.substring(7).startsWith("WEBVTT"), "头后不得再出现 WEBVTT");
        String alreadyVtt = "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\n文本\n";
        String again = SubtitleConverter.srtToVtt(alreadyVtt);
        assertEquals(1, again.split("WEBVTT", -1).length - 1, "重复转换不得叠加头");
    }

    @Test
    @DisplayName("srt→vtt：null→空串；空串→仅头")
    void srtToVttEmpty() {
        assertEquals("", SubtitleConverter.srtToVtt(null));
        assertEquals("WEBVTT\n\n", SubtitleConverter.srtToVtt(""));
    }

    @Test
    @DisplayName("decode：UTF-8 严格优先")
    void decodeUtf8() {
        byte[] bytes = "中文字幕\n".getBytes(StandardCharsets.UTF_8);
        assertEquals("中文字幕\n", SubtitleConverter.decode(bytes));
    }

    @Test
    @DisplayName("decode：UTF-8 失败回落 GBK（中文旧编码 SRT）")
    void decodeGbkFallback() {
        byte[] gbk = "中文字幕".getBytes(Charset.forName("GBK"));
        assertEquals("中文字幕", SubtitleConverter.decode(gbk));
    }

    @Test
    @DisplayName("decode：UTF-8/GBK 双失败 → 显式错误（禁猜测）")
    void decodeGarbageThrows() {
        byte[] garbage = new byte[]{ (byte) 0xFF, (byte) 0xFF, (byte) 0x80 };
        assertThrows(IllegalArgumentException.class, () -> SubtitleConverter.decode(garbage));
    }

    @Test
    @DisplayName("decode：null/空 → 空串")
    void decodeEmpty() {
        assertEquals("", SubtitleConverter.decode(null));
        assertEquals("", SubtitleConverter.decode(new byte[0]));
    }

    @Test
    @DisplayName("isSupported：srt/vtt/ass 受支持，其余拒绝")
    void formatSupport() {
        assertTrue(SubtitleConverter.isSupported("srt"));
        assertTrue(SubtitleConverter.isSupported("vtt"));
        assertTrue(SubtitleConverter.isSupported("ass"));
        assertFalse(SubtitleConverter.isSupported("rm"));
        assertFalse(SubtitleConverter.isSupported(""));
        assertFalse(SubtitleConverter.isSupported(null));
    }
}