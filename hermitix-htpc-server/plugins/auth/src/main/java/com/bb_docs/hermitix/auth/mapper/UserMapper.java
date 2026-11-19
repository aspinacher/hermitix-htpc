package com.bb_docs.hermitix.auth.mapper;

import com.bb_docs.hermitix.auth.model.UserRow;
import org.apache.ibatis.annotations.Param;

/** users 表 CRUD（FP-C15 身份底座）。record 无 setter 不能用 useGeneratedKeys（CP-3 教训），故 UserRow 为可变 POJO。 */
public interface UserMapper {

    /** 自增主键回填到 user.id（MyBatis keyProperty，需要 setter）。 */
    int insertUser(UserRow user);

    UserRow selectByUsername(@Param("username") String username);

    UserRow selectById(@Param("id") long id);

    int countUsers();

    int updateStatus(@Param("id") long id, @Param("status") String status);

    int deleteById(@Param("id") long id);
}
