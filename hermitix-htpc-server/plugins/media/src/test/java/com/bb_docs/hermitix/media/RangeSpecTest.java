package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.net.RangeSpec;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/** RangeSpec 全分支：bytes=start-end / bytes=start- / bytes=-suffix / 非法头 / 越界。 */
class RangeSpecTest {

    @Test
    void parsesExplicitRange() {
        RangeSpec spec = RangeSpec.parse("bytes=100-199", 1000);
        assertNotNull(spec);
        assertEquals(100, spec.start());
        assertEquals(199, spec.end());
        assertEquals(100, spec.length());
        assertEquals("bytes=100-199", spec.s3Header());
        assertEquals("bytes 100-199/1000", spec.contentRange(1000));
    }

    @Test
    void parsesOpenEndedRange() {
        RangeSpec spec = RangeSpec.parse("bytes=500-", 1000);
        assertNotNull(spec);
        assertEquals(500, spec.start());
        assertEquals(999, spec.end());
        assertEquals(500, spec.length());
    }

    @Test
    void parsesSuffixRange() {
        RangeSpec spec = RangeSpec.parse("bytes=-300", 1000);
        assertNotNull(spec);
        assertEquals(700, spec.start());
        assertEquals(999, spec.end());
        assertEquals(300, spec.length());
    }

    @Test
    void suffixLargerThanFileCoversWholeFile() {
        RangeSpec spec = RangeSpec.parse("bytes=-5000", 1000);
        assertNotNull(spec);
        assertEquals(0, spec.start());
        assertEquals(999, spec.end());
        assertEquals(1000, spec.length());
    }

    @Test
    void rejectsMalformedHeaders() {
        assertNull(RangeSpec.parse(null, 1000), "null 头");
        assertNull(RangeSpec.parse("   ", 1000), "空白头");
        assertNull(RangeSpec.parse("items=0-10", 1000), "非 bytes 单元");
        assertNull(RangeSpec.parse("bytes=", 1000), "空区间");
        assertNull(RangeSpec.parse("bytes=abc-def", 1000), "非数字");
        assertNull(RangeSpec.parse("bytes=10", 1000), "缺 dash");
    }

    @Test
    void rejectsOutOfBoundsRange() {
        assertNull(RangeSpec.parse("bytes=1000-1099", 1000), "start 越界");
        assertNull(RangeSpec.parse("bytes=200-100", 1000), "end < start");
        assertNull(RangeSpec.parse("bytes=-0", 1000), "suffix 必须为正");
        assertNull(RangeSpec.parse("bytes=0-10", 0), "空文件无有效区间");
    }

    @Test
    void clampsEndBeyondFileSize() {
        RangeSpec spec = RangeSpec.parse("bytes=900-5000", 1000);
        assertNotNull(spec);
        assertEquals(900, spec.start());
        assertEquals(999, spec.end());
        assertEquals(100, spec.length());
    }

    @Test
    void usesFirstSegmentAndIgnoresUnitCase() {
        RangeSpec spec = RangeSpec.parse("BYTES=0-99, 200-299", 1000);
        assertNotNull(spec);
        assertEquals(0, spec.start());
        assertEquals(99, spec.end());
    }
}
