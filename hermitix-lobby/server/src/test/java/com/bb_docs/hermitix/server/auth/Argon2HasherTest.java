package com.bb_docs.hermitix.server.auth;

import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;

class Argon2HasherTest {
    private final Argon2Hasher hasher = new Argon2Hasher();

    @Test
    void roundtrip() {
        String hash = hasher.hash("s3cret-pass");
        assertTrue(hash.startsWith("$argon2"));
        assertTrue(hasher.verify("s3cret-pass", hash));
    }

    @Test
    void rejectsWrongPassword() {
        String hash = hasher.hash("s3cret-pass");
        assertFalse(hasher.verify("wrong-pass", hash));
    }

    @Test
    void rejectsBlankEncoded() {
        assertFalse(hasher.verify("x", ""));
        assertFalse(hasher.verify("x", null));
    }
}