package com.bb_docs.hermitix.auth.mapper;

import com.bb_docs.hermitix.auth.model.CredentialRow;
import org.apache.ibatis.annotations.Param;

/** user_credentials：口令散列（algo=argon2id|bcrypt；BCrypt 存量验证通过后升级 Argon2id，04 §3）。 */
public interface UserCredentialMapper {

    int insertCredential(@Param("userId") long userId, @Param("algo") String algo, @Param("passwordHash") String passwordHash);

    CredentialRow selectByUserId(@Param("userId") long userId);

    /** 重写散列（登录升级 / 改密 / 管理员重置密码）。 */
    int updateCredential(@Param("userId") long userId, @Param("algo") String algo, @Param("passwordHash") String passwordHash);
}
