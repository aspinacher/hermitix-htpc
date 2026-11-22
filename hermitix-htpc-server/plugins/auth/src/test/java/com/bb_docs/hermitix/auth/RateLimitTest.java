package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C12 同 IP 限速（内存计数器过渡实现，P2 迁 cache 插件；内存有界）。 */
class RateLimitTest {

    private H2DataSupport.TestDataAccess data;
    private AuthServiceImpl auth;

    @BeforeEach
    void setUp() {
        data = H2DataSupport.migrated(H2DataSupport.uniqueTag());
        auth = AuthTestSupport.service(data, AuthTestSupport.config(java.util.Map.of("pair-rate-limit", "3")), null);
        auth.register("alice", "passw0rd123", null, "test-ip-" + System.nanoTime());
    }

    @AfterEach
    void tearDown() {
        AuthTestSupport.close(data);
    }

    @Test
    @DisplayName("同 IP 第 4 次创建配对：RATE_LIMITED（429 语义）")
    void sameIpRateLimited() {
        auth.createPair("10.9.9.9");
        auth.createPair("10.9.9.9");
        auth.createPair("10.9.9.9");
        assertEquals(3L, auth.rateCount("10.9.9.9"));
        ApiException failure = assertThrows(ApiException.class, () -> auth.createPair("10.9.9.9"));
        assertEquals(ErrorCode.RATE_LIMITED, failure.code());
        assertTrue(failure.getMessage().contains("频繁"));

        // 不同 IP 不受影响（key 隔离）
        auth.createPair("10.9.9.10");
    }
}
