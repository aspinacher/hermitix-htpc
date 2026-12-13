package com.bb_docs.hermitix.vision.service;

import java.security.SecureRandom;
import java.time.Instant;
import java.util.Base64;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 第238轮·§3 空间密码：相册解锁令牌注册表（服务端内存态）。
 *
 * <p>形态决策（设计文档 §3「短期空间令牌」的最小可审实现）：
 * <ul>
 *   <li>令牌 = 256bit 随机（SecureRandom），服务端持有（ albumId -> token,expiry ）；</li>
 *   <li>TTL 8 小时（设计文档口径），过期即需重输密码；</li>
 *   <li>**单实例有效**：进程重启后注册表清空，需重新解锁（dev01 单机场景满足；多实例需换 DB/Redis，文档已标注为后续项）。</li>
 * </ul>
 * 明文口令绝不入表、绝不入日志（规则：凭据禁现任何输出）。
 */
public final class AlbumUnlockRegistry {

    /** 令牌有效期（设计文档 §3：8 小时）。 */
    public static final long TTL_SECONDS = 8 * 3600;

    private static final SecureRandom RANDOM = new SecureRandom();

    /** albumId -> 令牌记录；并发安全（多用户同时解锁不同相册）。 */
    private static final Map<String, Token> TOKENS = new ConcurrentHashMap<>();

    private AlbumUnlockRegistry() {
    }

    private record Token(String value, long expiresAtEpochSec) {
        boolean alive() {
            return Instant.now().getEpochSecond() < expiresAtEpochSec;
        }
    }

    /** 签发新令牌（同专辑册重复解锁即换发，旧令牌立即失效）。 */
    public static String issue(String albumId) {
        byte[] raw = new byte[32];
        RANDOM.nextBytes(raw);
        String value = Base64.getUrlEncoder().withoutPadding().encodeToString(raw);
        TOKENS.put(albumId, new Token(value, Instant.now().getEpochSecond() + TTL_SECONDS));
        return value;
    }

    /** 校验令牌有效（不存在/过期/false 一律 false，不透原因）。 */
    public static boolean valid(String albumId, String token) {
        if (albumId == null || token == null || token.isEmpty()) {
            return false;
        }
        Token held = TOKENS.get(albumId);
        return held != null && held.alive() && held.value().equals(token);
    }

    /** 取消密码时清理该相册的令牌（避免「取消后仍能拿旧令牌」的歧义——本就无密码，仅为整洁）。 */
    public static void revoke(String albumId) {
        TOKENS.remove(albumId);
    }

    /** 清空全部（插件 stop / 测试用）。 */
    public static void clear() {
        TOKENS.clear();
    }
}
