package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.MediaLibraryTypes;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * Q-P17a-1: media library type contract (movie | tv).
 *
 * <p>Positive: known types parse; empty type defaults to movie.
 * <p>Negative: unknown type fails loudly on create; lenient parse returns null for legacy rows.
 *
 * <p>Note: ASCII-only on purpose (the media module does not pin the compiler encoding).
 */
class MediaLibraryTypesTest {

    @Test
    void knownTypesParseAndEmptyDefaultsToMovie() {
        assertEquals(MediaLibraryTypes.Type.MOVIE, MediaLibraryTypes.parse("movie"));
        assertEquals(MediaLibraryTypes.Type.TV, MediaLibraryTypes.parse("tv"));
        // Case and surrounding spaces are tolerated.
        assertEquals(MediaLibraryTypes.Type.TV, MediaLibraryTypes.parse("  TV "));
        // Empty type defaults to movie (never stored as null for new libraries).
        assertEquals(MediaLibraryTypes.Type.MOVIE, MediaLibraryTypes.parse(null));
        assertEquals(MediaLibraryTypes.Type.MOVIE, MediaLibraryTypes.parse("  "));
    }

    @Test
    void unknownTypeFailsLoudlyOnCreate() {
        IllegalArgumentException error = assertThrows(IllegalArgumentException.class,
                () -> MediaLibraryTypes.parse("anime"));
        // The message must list the accepted values so the caller can fix the request.
        assertEquals(true, error.getMessage().contains("movie|tv"));
    }

    @Test
    void legacyRowsParseLenientlyWithoutCrashing() {
        assertEquals(MediaLibraryTypes.Type.MOVIE, MediaLibraryTypes.parseOrNull("movie"));
        assertEquals(MediaLibraryTypes.Type.TV, MediaLibraryTypes.parseOrNull("tv"));
        // Legacy rows may hold any historical value or null: lenient parse must not throw.
        assertNull(MediaLibraryTypes.parseOrNull("anime"));
        assertNull(MediaLibraryTypes.parseOrNull(null));
        assertNull(MediaLibraryTypes.parseOrNull(""));
    }
}
