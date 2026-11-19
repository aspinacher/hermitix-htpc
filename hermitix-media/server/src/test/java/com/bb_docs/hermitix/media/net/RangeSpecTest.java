package com.bb_docs.hermitix.media.net;

import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

/** HTTP Range 解析单元测试（播放 seek / 断点续传的核心逻辑） */
class RangeSpecTest {

    private static final long SIZE = 10_000L;

    @Test
    @DisplayName("无 Range 头返回 null，表示请求完整文件")
    void noHeader() {
        assertNull(RangeSpec.parse(null, SIZE));
        assertNull(RangeSpec.parse("", SIZE));
        assertNull(RangeSpec.parse("   ", SIZE));
    }

    @Test
    @DisplayName("bytes=start-end 解析起止点")
    void startEnd() {
        RangeSpec r = RangeSpec.parse("bytes=0-999", SIZE);
        assertEquals(0, r.start());
        assertEquals(999, r.end());
        assertEquals(1000, r.length());
    }

    @Test
    @DisplayName("bytes=start- 表示取到文件末尾")
    void startToEnd() {
        RangeSpec r = RangeSpec.parse("bytes=5000-", SIZE);
        assertEquals(5000, r.start());
        assertEquals(SIZE - 1, r.end());
    }

    @Test
    @DisplayName("bytes=-500 表示取最后 500 字节")
    void suffix() {
        RangeSpec r = RangeSpec.parse("bytes=-500", SIZE);
        assertEquals(9500, r.start());
        assertEquals(9999, r.end());
    }

    @Test
    @DisplayName("end 超出文件大小时收敛到末字节")
    void clampEnd() {
        RangeSpec r = RangeSpec.parse("bytes=9000-999999", SIZE);
        assertEquals(9999, r.end());
    }

    @Test
    @DisplayName("多段 Range 只取第一段")
    void multiRange() {
        RangeSpec r = RangeSpec.parse("bytes=0-99,2000-2099", SIZE);
        assertEquals(0, r.start());
        assertEquals(99, r.end());
    }

    @Test
    @DisplayName("start 越界视为无法满足")
    void startOutOfRange() {
        assertNull(RangeSpec.parse("bytes=10000-", SIZE));
        assertNull(RangeSpec.parse("bytes=99999-", SIZE));
    }

    @Test
    @DisplayName("end 小于 start 视为非法")
    void endBeforeStart() {
        assertNull(RangeSpec.parse("bytes=500-100", SIZE));
    }

    @Test
    @DisplayName("非 bytes 单位或格式错误返回 null")
    void garbage() {
        assertNull(RangeSpec.parse("items=0-100", SIZE));
        assertNull(RangeSpec.parse("bytes=abc", SIZE));
        assertNull(RangeSpec.parse("bytes=-", SIZE));
    }

    @Test
    @DisplayName("生成 S3 Range 头与 Content-Range")
    void headers() {
        RangeSpec r = RangeSpec.parse("bytes=100-199", SIZE);
        assertEquals("bytes=100-199", r.s3Header());
        assertEquals("bytes 100-199/10000", r.contentRange(SIZE));
    }
}