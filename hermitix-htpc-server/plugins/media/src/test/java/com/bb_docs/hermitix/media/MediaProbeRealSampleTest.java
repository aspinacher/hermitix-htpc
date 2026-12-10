package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.MediaProbeService;
import org.junit.jupiter.api.Test;

import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Q-P17c: probe parsing against REAL ffprobe output samples.
 *
 * <p>Sample 1 (ffprobe-sample-empty-chapters.json) is a verbatim capture from the local ffprobe
 * (synthetic 2s h264 clip). Sample 2 (ffprobe-sample-with-chapters.json) is a HAND-WRITTEN sample
 * that covers the chapter branch (the synthetic clip has no chapters).
 *
 * <p>Note: ASCII-only on purpose (the media module does not pin the compiler encoding).
 */
class MediaProbeRealSampleTest {

    private static String sample(String name) {
        try (InputStream stream = MediaProbeRealSampleTest.class.getResourceAsStream(name)) {
            assertNotNull(stream, "sample must exist: " + name);
            return new String(stream.readAllBytes(), StandardCharsets.UTF_8);
        } catch (java.io.IOException error) {
            throw new IllegalStateException("cannot read sample " + name, error);
        }
    }

    @Test
    void realSampleWithoutChaptersIsParsed() {
        MediaProbeService.ProbeResult result = MediaProbeService.parseProbeJson(
                sample("/ffprobe-sample-empty-chapters.json"));
        assertTrue(result.chapters().isEmpty(), "real clip has no chapters");
        assertEquals(2, result.duration(), "real duration is 2 seconds");
        assertEquals(320, result.width(), "real width");
        assertEquals(240, result.height(), "real height");
        assertEquals("h264", result.codecVideo(), "real codec");
        assertEquals(43560, result.bitrate(), "real bit_rate");
    }

    @Test
    void timeValuesAcceptBothPlainSecondsAndClockForm() {
        assertEquals(2.0, MediaProbeService.parseTimeSeconds("2.000000"), 0.001);
        assertEquals(18.5, MediaProbeService.parseTimeSeconds("00:00:18.500000"), 0.001);
        assertEquals(64.0, MediaProbeService.parseTimeSeconds("00:01:04.000000"), 0.001);
        assertEquals(3723.0, MediaProbeService.parseTimeSeconds("01:02:03.000000"), 0.001);
        assertTrue(MediaProbeService.parseTimeSeconds("not-a-time") == null, "malformed value -> null");
        assertTrue(MediaProbeService.parseTimeSeconds("") == null, "empty value -> null");
    }

    @Test
    void sampleWithChaptersIsParsed() {
        MediaProbeService.ProbeResult result = MediaProbeService.parseProbeJson(
                sample("/ffprobe-sample-with-chapters.json"));
        List<MediaProbeService.MediaChapter> chapters = result.chapters();
        assertEquals(2, chapters.size(), "both chapters must be parsed");
        assertEquals("Prologue", chapters.get(0).title());
        assertEquals(0.0, chapters.get(0).startSeconds(), 0.001);
        assertEquals(18.5, chapters.get(0).endSeconds(), 0.001);
        assertEquals("Main", chapters.get(1).title());
        assertEquals(18.5, chapters.get(1).startSeconds(), 0.001);
        assertEquals(64.0, chapters.get(1).endSeconds(), 0.001);
        assertEquals(64, result.duration());
        assertEquals(1920, result.width());
    }
}
