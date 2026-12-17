package com.bb_docs.hermitix.server.api.security;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.time.Instant;
import java.util.Base64;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 第239轮·§3 空间密码：**各域通用**的解锁令牌注册表（media/music/book/docs/learn 复用；
 * vision 的 AlbumUnlockRegistry 委托本类，键统一为 `<pluginId>:<spaceId>` 避免跨域键碰撞）。
 *
 * <p>形态：256bit 随机令牌 + 服务端注册表 + TTL 8h；单实例有效（重启需重解，多实例为后续项）。
 * <p>明文口令绝不入表、绝不入日志（凭据禁现任何输出，与 §9 存储密钥同规则）。
 */
public final class SpaceUnlockRegistry {

    /** 令牌有效期（设计文档 §3：8 小时）。 */
    public static final long TTL_SECONDS = 8 * 3600;

    private static final SecureRandom RANDOM = new SecureRandom();

    /** spaceKey -> 令牌记录；并发安全（多用户同时解锁不同空间）。 */
    private static final Map<String, Token> TOKENS = new ConcurrentHashMap<>();

    private SpaceUnlockRegistry() {
    }

    private record Token(String value, long expiresAtEpochSec) {
        boolean alive() {
            return Instant.now().getEpochSecond() < expiresAtEpochSec;
        }
    }

    /** 签发新令牌（同空间重复解锁即换发，旧令牌立即失效）。 */
    public static String issue(String spaceKey) {
        byte[] raw = new byte[32];
        RANDOM.nextBytes(raw);
        String value = Base64.getUrlEncoder().withoutPadding().encodeToString(raw);
        TOKENS.put(spaceKey, new Token(value, Instant.now().getEpochSecond() + TTL_SECONDS));
        return value;
    }

    /** 校验令牌有效（不存在/过期/不匹配一律 false，不透原因）。 */
    public static boolean valid(String spaceKey, String token) {
        if (spaceKey == null || token == null || token.isEmpty()) {
            return false;
        }
        Token held = TOKENS.get(spaceKey);
        if (held == null || !held.alive()) {
            return false;
        }
        // 第279轮·附加小修：String.equals → 恒时比较（MessageDigest.isEqual 模式，照 auth/TokenHash.matchesHex
        // 写法本地实现——TokenHash 为 auth 包私有，跨插件/跨模块不许依赖；语义不变：不匹配一律 false）。
        return MessageDigest.isEqual(
                held.value().getBytes(StandardCharsets.UTF_8),
                token.getBytes(StandardCharsets.UTF_8));
    }

    /** 设密/取消密码时吊销（防旧令牌继续有效/歧义）。 */
    public static void revoke(String spaceKey) {
        TOKENS.remove(spaceKey);
    }

    /** 清空全部（测试用）。 */
    public static void clear() {
        TOKENS.clear();
    }
}
