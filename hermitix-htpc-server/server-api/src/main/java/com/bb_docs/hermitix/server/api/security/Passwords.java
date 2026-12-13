package com.bb_docs.hermitix.server.api.security;

import com.password4j.Argon2Function;
import com.password4j.Password;
import com.password4j.types.Argon2;

import java.security.SecureRandom;

/**
 * 空间口令散列工具（第238轮·§3 密码保护）：与 auth-plugin PasswordHasher 同参数档位（Argon2id
 * m=64MiB/t=3/p=1/32B；OWASP 2023 起步档，容器资源受限内实测可接受）。
 * 放在 server-api 是因为：密码能力要给**所有插件**用（相册/媒体库/歌单…），而 auth-plugin 的
 * PasswordHasher 是包私有且插件间不可见；password4j 由宿主父加载器提供（provided，01 §5）。
 *
 * <p>只提供散列与校验；**不回显明文、不回显散列**由调用方（端点层）保证。
 */
public final class Passwords {

    private static final String ALGO_ARGON2ID = "argon2id";

    private static final SecureRandom RANDOM = new SecureRandom();

    private static final Argon2Function ARGON2 =
            Argon2Function.getInstance(65536, 3, 1, 32, Argon2.ID);

    private Passwords() {
    }

    /** 新散列一律 Argon2id；返回串自带算法参数，verify 按参数自行解析。 */
    public static String hash(String rawPassword) {
        if (rawPassword == null || rawPassword.isEmpty()) {
            throw new IllegalArgumentException("口令不得为空");
        }
        return Password.hash(rawPassword).with(ARGON2).getResult();
    }

    /** 校验；hash 形态非法/算法不符一律 false（不抛细节，防枚举）。 */
    public static boolean verify(String rawPassword, String storedHash) {
        if (rawPassword == null || rawPassword.isEmpty() || storedHash == null || storedHash.isEmpty()) {
            return false;
        }
        try {
            return Password.check(rawPassword, storedHash).with(ARGON2);
        } catch (RuntimeException failure) {
            return false;
        }
    }

    /** 兜底强度检查：与 auth 登录同档（6..128），过短/过长直接拒在前。 */
    public static void requireStrength(String rawPassword) {
        if (rawPassword == null || rawPassword.length() < 6 || rawPassword.length() > 128) {
            throw new IllegalArgumentException("口令长度须 6..128");
        }
    }

    /** 算法标识（用于审计/展示，不回散列本身）。 */
    public static String algo() {
        return ALGO_ARGON2ID;
    }
}
