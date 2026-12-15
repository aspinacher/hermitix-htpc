package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.service.LrcParser;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * MUS-15 · LrcParser 纯函数单测（正反例）。
 * 语义基准=客户端 hermitix-music crates/hermitix-music/src/player.rs parse_lrc 族（双轨同源纪律）：
 * 时间标签形态、小数位截断/补足、元数据忽略、多标签共享文本、稳定排序、非法行跳过。
 */
class LrcParserTest {

    // ---------- parseTimestamp ----------

    @Test
    @DisplayName("时间标签正例：mm:ss / .x / .xx / .xxx（截断与补足），与客户端夹具同值")
    void timestampAcceptsStandardForms() {
        assertEquals(Long.valueOf(1500L), LrcParser.parseTimestamp("[00:01.50]"));
        assertEquals(Long.valueOf(62000L), LrcParser.parseTimestamp("[01:02]"));
        assertEquals(Long.valueOf(62500L), LrcParser.parseTimestamp("[01:02.5]"));
        assertEquals(Long.valueOf(62500L), LrcParser.parseTimestamp("[01:02.50]"));
        assertEquals(Long.valueOf(62567L), LrcParser.parseTimestamp("[01:02.567]"));
        assertEquals(Long.valueOf(62567L), LrcParser.parseTimestamp("[01:02.5678]"), "小数位超 3 位截断");
        assertEquals(Long.valueOf(0L), LrcParser.parseTimestamp("[00:00]"));
        assertEquals(Long.valueOf(59999L), LrcParser.parseTimestamp("[00:59.999]"));
    }

    @Test
    @DisplayName("时间标签反例：元数据 / 秒越界 / 字母 / 缺括号 / 秒段超两位 / 空小数 / 溢出 → null")
    void timestampRejectsInvalidForms() {
        assertNull(LrcParser.parseTimestamp("[ti:夜行]"));
        assertNull(LrcParser.parseTimestamp("[offset:500]"));
        assertNull(LrcParser.parseTimestamp("[1:99]"), "秒 ≥60");
        assertNull(LrcParser.parseTimestamp("[01:60.5]"));
        assertNull(LrcParser.parseTimestamp("[a:b]"));
        assertNull(LrcParser.parseTimestamp("[xx]"), "无冒号非时间形态");
        assertNull(LrcParser.parseTimestamp("00:01"), "缺括号");
        assertNull(LrcParser.parseTimestamp("[1:234]"), "秒段超过两位");
        assertNull(LrcParser.parseTimestamp("[01:02.]"), "小数位为空");
        assertNull(LrcParser.parseTimestamp("[01:02.x]"), "小数位非数字");
        assertNull(LrcParser.parseTimestamp("[1:2:3]"));
        assertNull(LrcParser.parseTimestamp(null));
        assertNull(LrcParser.parseTimestamp("[9223372036854775807:00]"), "折算溢出按非法");
    }

    // ---------- parse ----------

    @Test
    @DisplayName("全文解析：客户端夹具——元数据/多标签共享文本/稳定排序/非法行跳过")
    void parseMatchesClientFixture() {
        String text = "[ti:歌名]\n[00:12.00][00:36.00]副歌\n[00:01.00]主歌\n\n坏行无标签\n[xx]";
        List<LrcParser.Line> lines = LrcParser.parse(text);
        assertEquals(3, lines.size());
        assertEquals(1000L, lines.get(0).timeMs());
        assertEquals("主歌", lines.get(0).text());
        assertEquals(12000L, lines.get(1).timeMs());
        assertEquals("副歌", lines.get(1).text());
        assertEquals(36000L, lines.get(2).timeMs());
        assertEquals("副歌", lines.get(2).text(), "一行多标签共享文本");
    }

    @Test
    @DisplayName("空文本行（纯时间标签，如器乐占位）不进线表")
    void emptyTextTagsProduceNoLines() {
        assertEquals(0, LrcParser.parse("[00:01.00]").size());
        List<LrcParser.Line> lines = LrcParser.parse("[00:01.00]\n[00:02.00]词");
        assertEquals(1, lines.size());
        assertEquals(2000L, lines.get(0).timeMs());
    }

    @Test
    @DisplayName("BOM / CRLF 归一；同刻行保持文件序（稳定排序）")
    void parseNormalizesAndKeepsStableOrder() {
        List<LrcParser.Line> lines = LrcParser.parse("\uFEFF[00:01.00]甲\r\n[00:01.00]乙\r[00:02.00]丙");
        assertEquals(3, lines.size());
        assertEquals("甲", lines.get(0).text());
        assertEquals("乙", lines.get(1).text());
        assertEquals("丙", lines.get(2).text());
    }

    @Test
    @DisplayName("null/空文本 → 空表（读取宽容，不抛错）")
    void parseNullSafe() {
        assertTrue(LrcParser.parse(null).isEmpty());
        assertTrue(LrcParser.parse("").isEmpty());
    }

    // ---------- validate ----------

    @Test
    @DisplayName("validate 正例：元数据 + 时间戳 + offset/la + 器乐空行 + 大分钟数均通过")
    void validateAcceptsStandardLrc() {
        assertDoesNotThrow(() -> LrcParser.validate(
                "[ti:爱情悬崖]\n[ar:周杰伦]\n[offset:-500]\n[la:zh]\n[00:00.50]作词:方文山\n[01:02.00]\n[99:59.99]长曲行\n"));
    }

    @Test
    @DisplayName("validate 反例：无时间轴 → 报错")
    void validateRejectsMissingTimeline() {
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> LrcParser.validate("[ti:歌名]\n[ar:歌手]"));
        assertTrue(failure.getMessage().contains("无有效时间轴"), failure.getMessage());
    }

    @Test
    @DisplayName("validate 反例：无标签文本行（报错带行号）/ 空内容 / null")
    void validateRejectsUntaggedText() {
        IllegalArgumentException failure = assertThrows(IllegalArgumentException.class,
                () -> LrcParser.validate("[00:01.00]甲\n这是纯文本"));
        assertTrue(failure.getMessage().contains("第 2 行"), failure.getMessage());
        assertThrows(IllegalArgumentException.class, () -> LrcParser.validate("   "));
        assertThrows(IllegalArgumentException.class, () -> LrcParser.validate(null));
    }

    @Test
    @DisplayName("validate 反例：非法行首标签（[xx] / [1:99] / [01:60.5]）与未闭合标签")
    void validateRejectsBadTags() {
        assertThrows(IllegalArgumentException.class, () -> LrcParser.validate("[xx]甲"));
        assertThrows(IllegalArgumentException.class, () -> LrcParser.validate("[1:99]甲"));
        assertThrows(IllegalArgumentException.class, () -> LrcParser.validate("[01:60.5]甲"));
        IllegalArgumentException unclosed = assertThrows(IllegalArgumentException.class,
                () -> LrcParser.validate("[00:01 甲"));
        assertTrue(unclosed.getMessage().contains("未闭合"), unclosed.getMessage());
    }

    @Test
    @DisplayName("validate 容忍：行内残留方括号属文本；无文本元数据行合法")
    void validateAllowsTrailingBracketsInText() {
        assertDoesNotThrow(() -> LrcParser.validate("[00:01.00]词 [备注]\n[by:某人]"));
    }

    // ---------- decode ----------

    @Test
    @DisplayName("decode：UTF-8 优先，GBK 回落，双失败显式报错，空字节 → 空串")
    void decodeHandlesEncodings() throws Exception {
        String sample = "[00:01.00]中文歌词";
        assertEquals(sample, LrcParser.decode(sample.getBytes(StandardCharsets.UTF_8)));
        assertEquals(sample, LrcParser.decode(sample.getBytes("GBK")));
        assertEquals("", LrcParser.decode(null));
        assertEquals("", LrcParser.decode(new byte[0]));
        byte[] garbage = {(byte) 0xC3, (byte) 0x28, (byte) 0xFF, (byte) 0xFE};
        assertThrows(IllegalArgumentException.class, () -> LrcParser.decode(garbage));
    }
}