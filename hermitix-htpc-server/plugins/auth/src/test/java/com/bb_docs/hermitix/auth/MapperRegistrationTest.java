package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.auth.mapper.UserMapper;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C34 / media M-2 教训：启动断言声明的 mapper 全部已注册，缺失即 ApiException(INTERNAL)。 */
class MapperRegistrationTest {

    private H2DataSupport.TestDataAccess data;

    @BeforeEach
    void setUp() {
        data = H2DataSupport.migrated(H2DataSupport.uniqueTag());
    }

    @AfterEach
    void tearDown() {
        AuthTestSupport.close(data);
    }

    @Test
    @DisplayName("全部 mapper 已注册：断言通过")
    void allRegisteredPasses() {
        data.assertMappersRegistered(AuthMappers.all());
    }

    @Test
    @DisplayName("漏注册任一 mapper：断言快速失败并点名缺失类")
    void missingMapperFailsFast() {
        String tag = H2DataSupport.uniqueTag();
        H2DataSupport.TestDataAccess partial = H2DataSupport.migratedWith(tag,
                List.of(UserMapper.class));
        try (partial) {
            List<Class<?>> declared = new ArrayList<>(AuthMappers.all());
            ApiException failure = assertThrows(ApiException.class,
                    () -> partial.assertMappersRegistered(declared));
            assertEquals(ErrorCode.INTERNAL, failure.code());
            assertTrue(failure.getMessage().contains(com.bb_docs.hermitix.auth.mapper.SessionMapper.class.getName()),
                    "错误信息应点名缺失 mapper，实际: " + failure.getMessage());
        }
    }

    @Test
    @DisplayName("SPI 语义：mapper() 逐次调用可用，DataAccess 契约符合 api SPI")
    void mapperLookupWorks() {
        DataAccess access = data;
        assertTrue(access.dataSource() != null);
        assertEquals(0, access.mapper(UserMapper.class).countUsers(),
                "新库 users 表应为空（V1 迁移未含用户种子）");
        assertNotNull(access.mapper(com.bb_docs.hermitix.auth.mapper.SessionMapper.class).selectByUserId(999L));
    }
}
