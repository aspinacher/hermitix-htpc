package com.bb_docs.hermitix.storage;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第232轮：secretView 脱敏 + safeView 不回显密钥 + effectivePublicEndpoint 回落。
 * （DB 层 CRUD/resolve 走 taxonomy 同款 H2 集成测，下一批补。）
 * ASCII-only on purpose: the build does not pin a source encoding.
 */
class StorageProfileTest {

    private static StorageProfile profile(String endpoint, String publicEp) {
        StorageProfile p = new StorageProfile();
        p.setId("p1");
        p.setName("local");
        p.setScope(StorageProfile.SCOPE_GLOBAL);
        p.setEndpoint(endpoint);
        p.setPublicEndpoint(publicEp);
        p.setBucket("b");
        p.setAccessKey("ak");
        p.setSecretKey("sk");
        return p;
    }

    @Test
    void safeViewRedactsCredentials() {
        var view = StorageProfiles.safeView(profile("http://minio:9000", ""));
        assertEquals("***", view.get("accessKey"), "accessKey must be redacted");
        assertEquals("***", view.get("secretKey"), "secretKey must be redacted");
        // 非密钥字段明文
        assertEquals("http://minio:9000", view.get("endpoint"));
        assertEquals("local", view.get("name"));
    }

    @Test
    void emptyCredentialsShowBlankNotStars() {
        StorageProfile p = profile("http://minio:9000", "");
        p.setAccessKey("");
        p.setSecretKey(null);
        var view = StorageProfiles.safeView(p);
        assertEquals("", view.get("accessKey"), "blank key stays blank (never *** to avoid fake-value hint)");
        assertEquals("", view.get("secretKey"));
    }

    @Test
    void publicEndpointFallsBackToInternal() {
        assertEquals("http://pub:9000", profile("http://minio:9000", "http://pub:9000").effectivePublicEndpoint());
        assertEquals("http://minio:9000", profile("http://minio:9000", "").effectivePublicEndpoint());
        assertEquals("http://minio:9000", profile("http://minio:9000", null).effectivePublicEndpoint());
    }

    @Test
    void domainScopeFormat() {
        StorageProfile p = profile("http://minio:9000", "");
        p.setScope("domain:vision");
        var view = StorageProfiles.safeView(p);
        assertEquals("domain:vision", view.get("scope"));
        assertFalse(view.containsKey("secretKey") && "sk".equals(view.get("secretKey")), "never contains raw secret");
        assertTrue(view.get("bucket").equals("b"));
    }
}
