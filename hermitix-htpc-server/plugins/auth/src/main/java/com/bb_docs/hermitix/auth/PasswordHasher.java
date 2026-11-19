package com.bb_docs.hermitix.auth;

import com.password4j.Argon2Function;
import com.password4j.BcryptFunction;
import com.password4j.Password;
import com.password4j.types.Argon2;

import java.security.SecureRandom;

/**
 * 口令散列（03 CP-1）：Argon2id（password4j）为默认；存量 BCrypt 校验通过后由登录流程择机升级。
 * 不引入 spring-security-crypto（规范禁 Spring 系）。user_credentials.algo 记录算法标识。
 */
final class PasswordHasher {

    static final String ALGO_ARGON2ID = "argon2id";
    static final String ALGO_BCRYPT = "bcrypt";

    private static final SecureRandom RANDOM = new SecureRandom();

    // Argon2id：m=64MiB / t=3 / p=1 / 输出 32 字节（OWASP 2023 起步档，服务器容器资源受限内实测可接受）
    private static final Argon2Function ARGON2 =
            Argon2Function.getInstance(65536, 3, 1, 32, Argon2.ID);

    private PasswordHasher() {
    }

    /** 新散列一律 Argon2id。 */
    static String hash(String rawPassword) {
        return Password.hash(rawPassword).with(ARGON2).getResult();
    }

    static String currentAlgo() {
        return ALGO_ARGON2ID;
    }

    /** 按 algo 标识校验（BCrypt 存量兼容）。algo 与存储散列前缀不一致时以散列前缀为准。 */
    static boolean verify(String rawPassword, String algo, String storedHash) {
        if (rawPassword == null || storedHash == null || storedHash.isBlank()) {
            return false;
        }
        return switch (detectAlgo(algo, storedHash)) {
            case ALGO_BCRYPT -> {
                BcryptFunction bcrypt = BcryptFunction.getInstanceFromHash(storedHash);
                yield bcrypt != null && Password.check(rawPassword, storedHash).with(bcrypt);
            }
            case ALGO_ARGON2ID -> Password.check(rawPassword, storedHash).with(ARGON2);
            default -> false;
        };
    }

    /** 登录校验通过且 algo != argon2id 时，需要重哈希升级。 */
    static boolean needsUpgrade(String algo) {
        return !ALGO_ARGON2ID.equalsIgnoreCase(algo == null ? "" : algo.trim());
    }

    private static String detectAlgo(String algo, String storedHash) {
        String normalized = algo == null ? "" : algo.trim().toLowerCase(java.util.Locale.ROOT);
        if (ALGO_BCRYPT.equals(normalized) || storedHash.startsWith("$2a$") || storedHash.startsWith("$2b$")
                || storedHash.startsWith("$2y$")) {
            return ALGO_BCRYPT;
        }
        if (ALGO_ARGON2ID.equals(normalized) || storedHash.startsWith("$argon2")) {
            return ALGO_ARGON2ID;
        }
        return ALGO_ARGON2ID;
    }

    /** selector:validator 之 validator 段随机生成（128 bit）。 */
    static String randomToken() {
        byte[] bytes = new byte[16];
        RANDOM.nextBytes(bytes);
        StringBuilder sb = new StringBuilder(bytes.length * 2);
        for (byte b : bytes) {
            sb.append(Character.forDigit((b >> 4) & 0xF, 16));
            sb.append(Character.forDigit(b & 0xF, 16));
        }
        return sb.toString();
    }
}
