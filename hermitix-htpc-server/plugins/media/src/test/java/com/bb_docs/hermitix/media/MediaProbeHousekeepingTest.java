package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.MediaProbeService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Q-P17c-C2: lazy housekeeping for the probe cache.
 *
 * <p>Positive: a cleanup is due only after the interval; Negative: a recent cleanup suppresses the next one.
 *
 * <p>Note: ASCII-only on purpose (the media module does not pin the compiler encoding).
 */
class MediaProbeHousekeepingTest {

    @BeforeEach
    void setUp() {
        MediaProbeService.invalidateAll();
    }

    @Test
    void cleanupIsDueOnlyAfterTheInterval() {
        long now = 1000000L;
        assertTrue(MediaProbeService.cleanupDue(0L, now, 300000L), "first cleanup must run");
        assertFalse(MediaProbeService.cleanupDue(now, now + 1000L, 300000L), "recent cleanup suppresses the next one");
        assertTrue(MediaProbeService.cleanupDue(now, now + 300000L, 300000L), "due again after the interval");
    }

    @Test
    void minimumIntervalAppliesEvenForSmallTtl() {
        long now = 5000000L;
        assertFalse(MediaProbeService.cleanupDue(now, now + 1000L, 1000L), "minimum interval protects the database");
        assertTrue(MediaProbeService.cleanupDue(now, now + 60000L, 1000L), "due after the minimum interval");
    }
}
