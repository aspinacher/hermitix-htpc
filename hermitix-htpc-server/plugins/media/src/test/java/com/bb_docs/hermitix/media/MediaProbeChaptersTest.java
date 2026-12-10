package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.MediaProbeService;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Q-P17c: ffprobe chapter JSON parsing (pure function).
 *
 * <p>Positive: chapters are parsed with title and time range; container without chapters -> empty list.
 * <p>Negative: non-JSON output -> explicit failure (never a fabricated empty success).
 *
 * <p>Note: ASCII-only on purpose (the media module does not pin the compiler encoding).
 */
class MediaProbeChaptersTest {

    private static final String WITH_CHAPTERS = "{"
            + "\"chapters\":["
            + "{\"id\":0,\"title\":\"Prologue\",\"start_time\":\"0.000000\",\"end_time\":\"18.500000\"},"
            + "{\"id\":1,\"title\":\"Main\",\"start_time\":\"18.500000\",\"end_time\":\"64.000000\"}"
            + "],"
            + "\"format\":{\"duration\":\"64.000000\"},"
            + "\"streams\":[{\"codec_name\":\"hevc\",\"width\":3840,\"height\":2160}]"
            + "}";

    @Test
    void parsesChaptersWithTitleAndRange() {
        MediaProbeService.ProbeResult result = MediaProbeService.parseProbeJson(WITH_CHAPTERS);
        List<MediaProbeService.MediaChapter> chapters = result.chapters();
        assertEquals(2, chapters.size(), "both chapters must be parsed");
        assertEquals("Prologue", chapters.get(0).title());
        assertEquals(0.0, chapters.get(0).startSeconds(), 0.001);
        assertEquals(18.5, chapters.get(0).endSeconds(), 0.001);
        assertEquals("Main", chapters.get(1).title());
        assertEquals(64.0, chapters.get(1).endSeconds(), 0.001);
        // Container metadata is read as well (duration / resolution / codec).
        assertEquals(64, result.duration());
        assertEquals(3840, result.width());
        assertEquals(2160, result.height());
        assertEquals("hevc", result.codecVideo());
    }

    @Test
    void containerWithoutChaptersYieldsEmptyList() {
        MediaProbeService.ProbeResult result = MediaProbeService.parseProbeJson("{\"format\":{\"duration\":\"10.0\"}}");
        assertTrue(result.chapters().isEmpty(), "no chapters key -> empty list (not a failure)");
        assertEquals(10, result.duration());
    }

    @Test
    void nonJsonOutputFailsExplicitly() {
        assertThrows(IllegalStateException.class, () -> MediaProbeService.parseProbeJson("ffprobe: command not found"));
        assertThrows(IllegalStateException.class, () -> MediaProbeService.parseProbeJson(""));
    }
}
