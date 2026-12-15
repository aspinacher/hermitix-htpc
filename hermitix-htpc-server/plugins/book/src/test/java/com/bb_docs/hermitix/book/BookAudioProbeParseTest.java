package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.service.BookAudioProbeService;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * BOO-21 探测纯函数测试（**无需 ffprobe 二进制**——parseProbeJson/parseTimeSeconds/isFresh 皆纯函数）。
 * ffprobe JSON 样本按真实输出形态构造（chapters 数组 + format.duration；时间 HH:MM:SS.frac 或纯秒）。
 * 正则行逐字复制自已验收的 media MediaProbeService → 同语义同 proven。
 */
class BookAudioProbeParseTest {

    @Test
    @DisplayName("章节 + 时长解析：2 章节（HH:MM:SS.frac 形态）+ duration 取整秒")
    void parsesChaptersAndDuration() {
        String json = """
                {
                  "program_version": "N-11032-g",
                  "chapters": [
                    {"id":0,"time_base":"1/1000","start":0,"start_time":"00:00:00.000000","end":360000,"end_time":"00:06:00.000000","metadata":{"title":"第一章 序言"}},
                    {"id":1,"time_base":"1/1000","start":360000,"start_time":"00:06:00.000000","end":720000,"end_time":"00:12:00.000000","metadata":{"title":"第二章 正文"}}
                  ],
                  "format": {"filename":"book.m4b","duration":"3600.400000","size":"12345","format_name":"mov,mp4,m4a,3gp,3g2,mj2"}
                }
                """;
        BookAudioProbeService.ProbeResult result = BookAudioProbeService.parseProbeJson(json);
        assertEquals(2, result.chapters().size());
        BookAudioProbeService.Chapter first = result.chapters().get(0);
        assertEquals(0, first.index());
        assertEquals("第一章 序言", first.title());
        assertEquals(0.0, first.startSeconds());
        assertEquals(360.0, first.endSeconds());
        BookAudioProbeService.Chapter second = result.chapters().get(1);
        assertEquals(1, second.index());
        assertEquals("第二章 正文", second.title());
        assertEquals(360.0, second.startSeconds());
        assertEquals(720.0, second.endSeconds());
        assertEquals(3600, result.durationSeconds(), "duration 取整秒");
    }

    @Test
    @DisplayName("无 chapters 键 → 空列表（容器无章节=正常态，非失败）；duration 照常解析")
    void noChaptersIsEmptyListSuccess() {
        String json = """
                {"streams":[{"index":0,"codec_name":"aac","codec_type":"audio"}],"format":{"duration":"60.000000"}}
                """;
        BookAudioProbeService.ProbeResult result = BookAudioProbeService.parseProbeJson(json);
        assertTrue(result.chapters().isEmpty(), "无章节键=空列表");
        assertEquals(60, result.durationSeconds());
    }

    @Test
    @DisplayName("时间解析纯函数：纯秒/HH:MM:SS.frac 合法；空/非法/超段数 → null（不猜）")
    void parseTimeSecondsForms() {
        assertEquals(2.0, BookAudioProbeService.parseTimeSeconds("2.000000"));
        assertEquals(18.5, BookAudioProbeService.parseTimeSeconds("00:00:18.500000"));
        assertEquals(64.0, BookAudioProbeService.parseTimeSeconds("00:01:04.000000"));
        assertEquals(62.0, BookAudioProbeService.parseTimeSeconds("1:2"));
        assertNull(BookAudioProbeService.parseTimeSeconds(""));
        assertNull(BookAudioProbeService.parseTimeSeconds("   "));
        assertNull(BookAudioProbeService.parseTimeSeconds(null));
        assertNull(BookAudioProbeService.parseTimeSeconds("abc"));
        assertNull(BookAudioProbeService.parseTimeSeconds("00:00:00:00"), "4 段非法");
    }

    @Test
    @DisplayName("输出不可解析 → 显式失败（禁编造）：null/空白/非 JSON 对象")
    void malformedOutputFailsExplicit() {
        assertThrows(IllegalStateException.class, () -> BookAudioProbeService.parseProbeJson(null));
        assertThrows(IllegalStateException.class, () -> BookAudioProbeService.parseProbeJson("  "));
        assertThrows(IllegalStateException.class, () -> BookAudioProbeService.parseProbeJson("[1,2]"));
        assertThrows(IllegalStateException.class, () -> BookAudioProbeService.parseProbeJson("not json"));
    }

    @Test
    @DisplayName("章节缺 id → 顺序回退 index；缺失字段 → null（禁猜）；duration 缺失 → null")
    void chapterIndexFallbackAndNullableFields() {
        String json = """
                {"chapters":[{"start_time":"00:00:05.000000","end_time":"00:00:10.000000"},{"id":7,"title":"T"}],"format":{}}
                """;
        BookAudioProbeService.ProbeResult result = BookAudioProbeService.parseProbeJson(json);
        assertEquals(2, result.chapters().size());
        assertEquals(0, result.chapters().get(0).index(), "无 id → 顺序回退");
        assertEquals(5.0, result.chapters().get(0).startSeconds());
        assertEquals(10.0, result.chapters().get(0).endSeconds());
        assertNull(result.chapters().get(0).title(), "缺 title → null，不猜");
        assertEquals(7, result.chapters().get(1).index());
        assertEquals("T", result.chapters().get(1).title());
        assertNull(result.chapters().get(1).startSeconds(), "缺 start_time → null，不猜");
        assertNull(result.durationSeconds(), "缺 duration → null，不猜");
    }

    @Test
    @DisplayName("缓存新鲜度纯函数：ttl≤0 恒 false；未过期 true；到期/过期 false")
    void cacheFreshnessRule() {
        assertTrue(BookAudioProbeService.isFresh(1000, 999, 500));
        assertFalse(BookAudioProbeService.isFresh(1000, 1000, 500), "到期时刻即失效");
        assertFalse(BookAudioProbeService.isFresh(1000, 1001, 500));
        assertFalse(BookAudioProbeService.isFresh(1000, 500, 0), "ttl=0 关闭缓存");
        assertFalse(BookAudioProbeService.isFresh(1000, 500, -1));
    }
}
