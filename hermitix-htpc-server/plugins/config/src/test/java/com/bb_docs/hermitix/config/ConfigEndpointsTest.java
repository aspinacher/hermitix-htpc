package com.bb_docs.hermitix.config;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第230轮：密钥键名判定——secret/password/token/credential/api-key/private-key 命中即只写不读。
 * ASCII-only on purpose: the build does not pin a source encoding.
 */
class ConfigEndpointsTest {

    @Test
    void secretLikeKeysDetected() {
        for (String k : new String[] {
                "plugins.media.s3.secret-key",
                "plugins.data.db.password",
                "server.jwt-secret",
                "plugins.auth.token-ttl",
                "plugins.media.s3.accessKey", "plugins.x.api_key", "plugins.y.private-key"}) {
            assertTrue(ConfigEndpoints.isSecretKey(k), "must be secret: " + k);
        }
    }

    @Test
    void normalKeysNotSecret() {
        for (String k : new String[] {
                "plugins.media.s3.endpoint",
                "plugins.media.s3.public-endpoint",
                "plugins.media.s3.bucket",
                "plugins.media.s3.region",
                "server.port"}) {
            assertFalse(ConfigEndpoints.isSecretKey(k), "must not be secret: " + k);
        }
    }
}
