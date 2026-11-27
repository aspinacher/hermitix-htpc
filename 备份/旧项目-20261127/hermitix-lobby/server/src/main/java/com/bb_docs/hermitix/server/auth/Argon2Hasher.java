package com.bb_docs.hermitix.server.auth;

import com.password4j.Argon2Function;
import com.password4j.HashBuilder;
import com.password4j.Password;
import com.password4j.types.Argon2;

/// Argon2id 口令哈希（PHC 格式，password4j，无 Spring Security）。
/// 注意：随机盐在 PHC 串中，verify 用 getInstanceFromHash 重建参数。
public class Argon2Hasher {
    private static final int MEMORY = 65536;
    private static final int ITERATIONS = 3;
    private static final int PARALLELISM = 1;
    private static final int LENGTH = 32;

    private Argon2Function base() {
        return Argon2Function.getInstance(MEMORY, ITERATIONS, PARALLELISM, LENGTH, Argon2.ID);
    }

    public String hash(String raw) {
        HashBuilder builder = Password.hash(raw);
        return builder.addRandomSalt(16).with(base()).getResult();
    }

    public boolean verify(String raw, String encoded) {
        if (encoded == null || encoded.isBlank()) return false;
        try {
            // PHC 串自带盐与参数
            Argon2Function fn = Argon2Function.getInstanceFromHash(encoded);
            return Password.check(raw, encoded).with(fn);
        } catch (Exception e) {
            return false;
        }
    }
}
