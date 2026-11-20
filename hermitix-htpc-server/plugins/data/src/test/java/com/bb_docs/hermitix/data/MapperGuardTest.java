package com.bb_docs.hermitix.data;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** mapper 注册缺失断言（media M-2 教训：未 addMapper 的运行期 BindingException 前置到启动期）。 */
class MapperGuardTest {

    private DataAccess data;

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    interface UnknownMapper {
    }

    @Test
    @DisplayName("未注册 mapper：断言抛 ApiException(INTERNAL) 且点名缺失类")
    void unregisteredMapperFailsFast() {
        data = H2Support.migrated(H2Support.uniqueTag());
        ApiException failure = assertThrows(ApiException.class,
                () -> data.assertMappersRegistered(List.of(NoteMapper.class, UnknownMapper.class)));
        assertEquals(ErrorCode.INTERNAL, failure.code());
        assertTrue(failure.getMessage().contains(UnknownMapper.class.getName()),
                "错误信息应包含缺失 mapper 全限定名，实际: " + failure.getMessage());
    }

    @Test
    @DisplayName("已注册 mapper：断言通过，不抛")
    void registeredMappersPass() {
        data = H2Support.migrated(H2Support.uniqueTag());
        data.assertMappersRegistered(List.of(NoteMapper.class));
    }
}
