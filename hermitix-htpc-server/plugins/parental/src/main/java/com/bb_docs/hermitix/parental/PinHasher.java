package com.bb_docs.hermitix.parental;

import com.password4j.Argon2Function;
import com.password4j.Password;
import com.password4j.types.Argon2;

/**
 * PIN 散列（批准提案③：argon2id 服务端校验=B-17 终签，02-卷A4:72）。

 * <p>参数与 auth PasswordHasher.java:16 完全一致（m=64MiB/t=3/p=1/输出 32 字节，OWASP 2023 起步档）——
 * auth 侧 PasswordHasher 为包私有不可复用，此处同算法同参数独立实现（password4j 由宿主父加载器
 * parent-first 加载，auth pom 同款 provided 口径）。明文 PIN 不落日志（SpaceUnlockRegistry.java:14 凭据纪律）。</p>
 */
final class PinHasher {

    private static final Argon2Function ARGON2 = Argon2Function.getInstance(65536, 3, 1, 32, Argon2.ID);

    private PinHasher() {
    }

    /** 新 PIN 一律 Argon2id。 */
    static String hash(String pin) {
        return Password.hash(pin).with(ARGON2).getResult();
    }

    static boolean verify(String pin, String storedHash) {
        if (pin == null || storedHash == null || storedHash.isBlank()) {
            return false;
        }
        return Password.check(pin, storedHash).with(ARGON2);
    }
}
