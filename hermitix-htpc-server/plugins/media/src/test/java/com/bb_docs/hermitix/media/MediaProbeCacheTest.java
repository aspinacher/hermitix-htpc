package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.MediaProbeService;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Q-P17c-C: probe cache freshness rule (pure function).
 *
 * <p>Positive: a fresh entry is reused; Negative: expired entry is not reused, and ttl=0 disables caching.
 *
 * <p>Note: ASCII-only on purpose (the media module does not pin the compiler encoding).
 */
class MediaProbeCacheTest {

    @Test
    void freshEntryIsReusedAndExpiredEntryIsNot() {
        assertTrue(MediaProbeService.isFresh(1_000L, 500L, 1_000L), "not expired -> fresh");
        assertFalse(MediaProbeService.isFresh(1_000L, 1_000L, 1_000L), "expiry instant -> not fresh");
        assertFalse(MediaProbeService.isFresh(1_000L, 1_500L, 1_000L), "past expiry -> not fresh");
    }

    @Test
    void zeroTtlDisablesCaching() {
        assertFalse(MediaProbeService.isFresh(Long.MAX_VALUE, 0L, 0L), "ttl=0 -> never fresh (cache disabled)");
    }
}
