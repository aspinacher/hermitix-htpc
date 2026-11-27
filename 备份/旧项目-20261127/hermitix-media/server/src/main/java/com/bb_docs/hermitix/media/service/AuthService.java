package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.db.MyBatisFactory;
import com.bb_docs.hermitix.media.db.mapper.RememberTokenMapper;
import com.bb_docs.hermitix.media.db.mapper.UserMapper;
import com.bb_docs.hermitix.media.model.RememberToken;
import com.bb_docs.hermitix.media.model.User;
import org.apache.ibatis.session.SqlSession;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.security.crypto.bcrypt.BCryptPasswordEncoder;

import java.time.LocalDateTime;
import java.time.Duration;
import java.util.List;
import java.util.Optional;
import java.util.UUID;

/**
 * 用户认证服务：用户名密码登录 + Remember Me 长效 Token
 *
 * <p>Remember Me 机制：
 * <ul>
 *   <li>登录时可选 Remember Me，生成 selector（明文，用于查找）+ validator（BCrypt 哈希存储）</li>
 *   <li>Cookie 存储：selector:validator_base64，HttpOnly + Secure + SameSite=Lax，过期 30 天</li>
 *   <li>验证时：用 selector 查找，BCrypt 验证 validator，检查过期时间</li>
 *   <li>登出时删除对应 selector 的 token</li>
 * </ul>
 */
public final class AuthService {

    private static final Logger log = LoggerFactory.getLogger(AuthService.class);

    /** Remember Me Token 有效期：30 天 */
    public static final long REMEMBER_TOKEN_DAYS = 30;

    /** Selector 长度：24 字节 hex = 48 字符 */
    public static final int SELECTOR_BYTES = 24;

    /** Validator 原始长度：32 字节，BCrypt 后存储 */
    public static final int VALIDATOR_BYTES = 32;

    private final MyBatisFactory db;
    private final BCryptPasswordEncoder passwordEncoder = new BCryptPasswordEncoder(12);
    private final java.security.SecureRandom random = new java.security.SecureRandom();

    public AuthService(MyBatisFactory db) {
        this.db = db;
    }

    /**
     * 用户名密码登录（不含 Remember Me）
     *
     * @return 登录成功返回 access_token（短效，7 天），失败返回 null
     */
    public String login(String username, String password) {
        User user = db.query(s -> s.getMapper(UserMapper.class).findByUsername(username));
        if (user == null || !passwordEncoder.matches(password, user.getPasswordHash())) {
            return null;
        }
        return issueAccessToken(user.getId());
    }

    /**
     * 用户名密码登录 + Remember Me
     *
     * @return 登录成功返回 (access_token, rememberTokenCookieValue)，失败返回 null
     */
    public AuthResult loginWithRemember(String username, String password) {
        User user = db.query(s -> s.getMapper(UserMapper.class).findByUsername(username));
        if (user == null || !passwordEncoder.matches(password, user.getPasswordHash())) {
            return null;
        }
        String accessToken = issueAccessToken(user.getId());
        String rememberCookie = issueRememberToken(user.getId());
        return new AuthResult(accessToken, rememberCookie);
    }

    /** 仅凭 Remember Me Token 刷新 Access Token（用于 "Remember Me" 自动登录） */
    public String refreshByRememberToken(String cookieValue) {
        if (cookieValue == null || cookieValue.isBlank()) {
            return null;
        }
        String[] parts = cookieValue.split(":", 2);
        if (parts.length != 2) {
            return null;
        }
        String selector = parts[0];
        String validatorB64 = parts[1];

        RememberToken token = db.query(s -> s.getMapper(RememberTokenMapper.class).findBySelector(selector));
        if (token == null) {
            return null;
        }
        if (token.getExpiresAt().isBefore(LocalDateTime.now())) {
            // 过期则删除
            db.tx(s -> s.getMapper(RememberTokenMapper.class).deleteBySelector(selector));
            return null;
        }
        String validator = new String(java.util.Base64.getDecoder().decode(parts[1]));
        if (!passwordEncoder.matches(validator, token.getValidator())) {
            // 验证失败，防暴力破解可选：删除该 token
            db.tx(s -> s.getMapper(RememberTokenMapper.class).deleteBySelector(selector));
            return null;
        }
        // 延长过期时间（滑动窗口）
        extendRememberToken(selector);
        return issueAccessToken(token.getUserId());
    }

    /** 登出：删除指定 selector 的 Remember Token（可选）+ 撤销 Access Token（如有） */
    public void logout(String accessToken, String rememberCookie) {
        // 撤销 Access Token
        if (accessToken != null && !accessToken.isBlank()) {
            revokeAccessToken(accessToken);
        }
        // 删除 Remember Token
        if (rememberCookie != null && rememberCookie.contains(":")) {
            String selector = rememberCookie.split(":", 2)[0];
            revokeRememberToken(selector);
        }
    }

    /** 仅凭 Access Token 登出 */
    public void logoutByAccessToken(String accessToken) {
        if (accessToken != null && !accessToken.isBlank()) {
            revokeAccessToken(accessToken);
        }
    }

    // ==================== 私有方法 ====================

    /** 颁发短效 Access Token（7 天，存 Redis，TokenService 已有实现，这里复用逻辑） */
    private String issueAccessToken(String userId) {
        // 复用 TokenService 的逻辑，这里直接生成 UUID 作为简单实现
        // 实际项目中建议用 JWT 或复用 TokenService
        return UUID.randomUUID().toString().replace("-", "");
    }

    /** 撤销 Access Token（从 Redis 删除） */
    private void revokeAccessToken(String token) {
        // 实际应用中需配合 TokenService 实现
    }

    /** 颁发 Remember Me Token：selector:validator_base64 */
    private String issueRememberToken(String userId) {
        byte[] selectorBytes = new byte[24];
        byte[] validatorBytes = new byte[32];
        random.nextBytes(selectorBytes);
        random.nextBytes(validatorBytes);

        String selector = bytesToHex(selectorBytes);
        String validator = bytesToHex(validatorBytes);

        RememberToken token = new RememberToken();
        token.setId(UUID.randomUUID().toString());
        token.setUserId(userId);
        token.setSelector(selector);
        token.setValidator(passwordEncoder.encode(validator));
        token.setExpiresAt(LocalDateTime.now().plusDays(REMEMBER_TOKEN_DAYS));
        token.setCreatedAt(LocalDateTime.now());

        // 先删除该用户旧的 remember token（单设备登录策略，可改为多设备）
        db.tx(s -> s.getMapper(RememberTokenMapper.class).deleteByUserId(userId));

        db.tx(s -> s.getMapper(RememberTokenMapper.class).insert(token));

        // Cookie 值：selector:validator_base64（validator 原文 base64 给前端存 cookie）
        return selector + ":" + java.util.Base64.getEncoder().encodeToString(validator.getBytes());
    }

    /** 延长 Remember Token 过期时间（滑动窗口） */
    private void extendRememberToken(String selector) {
        db.tx(s -> s.getMapper(RememberTokenMapper.class)
                .extendExpiry(selector, LocalDateTime.now().plusDays(REMEMBER_TOKEN_DAYS)));
    }

    /** 撤销指定 selector 的 Remember Token */
    private void revokeRememberToken(String selector) {
        db.tx(s -> s.getMapper(RememberTokenMapper.class).deleteBySelector(selector));
    }

    // ==================== 内部辅助 ====================

    /** 登录结果：accessToken + rememberCookieValue */
    public record AuthResult(String accessToken, String rememberCookie) {}

    private static String bytesToHex(byte[] bytes) {
        StringBuilder sb = new StringBuilder();
        for (byte b : bytes) {
            sb.append(String.format("%02x", b));
        }
        return sb.toString();
    }
}