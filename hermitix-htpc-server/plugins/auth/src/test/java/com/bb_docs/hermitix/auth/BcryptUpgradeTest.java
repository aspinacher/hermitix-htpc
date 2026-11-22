package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.auth.mapper.UserCredentialMapper;
import com.bb_docs.hermitix.auth.model.CredentialRow;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 04 §3 合并迁移：存量 BCrypt 校验通过后登录即升级 Argon2id（新写一律 Argon2id）。 */
class BcryptUpgradeTest {

    private H2DataSupport.TestDataAccess data;
    private AuthServiceImpl auth;

    @BeforeEach
    void setUp() {
        data = H2DataSupport.migrated(H2DataSupport.uniqueTag());
        auth = AuthTestSupport.service(data);
    }

    @AfterEach
    void tearDown() {
        AuthTestSupport.close(data);
    }

    @Test
    @DisplayName("BCrypt 存量用户登录成功且 algo 升级为 argon2id，升级后再次登录仍通过")
    void bcryptLegacyUpgradedOnLogin() {
        AuthTestSupport.seedBcryptUser(data, "legacy", "legacy-pass-1");

        CredentialRow before = data.mapper(UserCredentialMapper.class).selectByUserId(1L);
        assertEquals("bcrypt", before.algo());
        assertTrue(before.passwordHash().startsWith("$2"));

        AuthServiceImpl.AuthTokens tokens = auth.login("legacy", "legacy-pass-1", "pc-1", false, "test-ip-" + System.nanoTime());
        assertNotNull(tokens.access());
        Principal principal = auth.authenticate(tokens.access());
        assertEquals("legacy", principal.username());

        CredentialRow after = data.mapper(UserCredentialMapper.class).selectByUserId(1L);
        assertEquals("argon2id", after.algo());
        assertTrue(after.passwordHash().startsWith("$argon2id$"));

        AuthServiceImpl.AuthTokens again = auth.login("legacy", "legacy-pass-1", "pc-1", false, "test-ip-" + System.nanoTime());
        auth.authenticate(again.access());
    }

    @Test
    @DisplayName("BCrypt 用户密码错误仍拒（不误升级、不误发 token）")
    void bcryptWrongPasswordRejected() {
        AuthTestSupport.seedBcryptUser(data, "legacy", "legacy-pass-1");
        ApiException failure = assertThrows(ApiException.class,
                () -> auth.login("legacy", "not-it", "pc-1", false, "test-ip-" + System.nanoTime()));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        CredentialRow unchanged = data.mapper(UserCredentialMapper.class).selectByUserId(1L);
        assertEquals("bcrypt", unchanged.algo(), "校验失败不得重写散列");
    }
}
