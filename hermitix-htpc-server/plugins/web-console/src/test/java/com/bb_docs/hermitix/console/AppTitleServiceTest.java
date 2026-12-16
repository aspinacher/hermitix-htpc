package com.bb_docs.hermitix.console;

import com.bb_docs.hermitix.console.mapper.AppSettingMapper;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 应用标题持久化服务（app_settings 表）：默认值 / 保存读回 / **重启持久**（新实例读回）/
 * 覆盖写 / 校验拒绝（空/超长）。H2 跑生产 mapper XML + 真实 Flyway 迁移。
 */
class AppTitleServiceTest {

    private ConsoleH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = ConsoleH2DataAccess.start();
        data.migrate(List.of(ConsoleH2DataAccess.MIGRATION_LOCATION), ConsoleH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(AppSettingMapper.class));
        data.assertMappersRegistered(List.of(AppSettingMapper.class));
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    @DisplayName("未配置时返回默认标题 Hermitix HTPC")
    void defaultTitleWhenUnset() {
        AppTitleService service = new AppTitleService(data);
        assertEquals(AppTitleService.DEFAULT_TITLE, service.title());
        assertEquals("Hermitix HTPC", AppTitleService.DEFAULT_TITLE);
        // 默认值不落库：public 读不产生写入
        assertNull(data.mapper(AppSettingMapper.class).findByKey(AppTitleService.KEY));
    }

    @Test
    @DisplayName("保存后读回（trim + 缓存）")
    void saveThenReadBack() {
        AppTitleService service = new AppTitleService(data);
        String saved = service.save("  我的家庭媒体中心  ", "tester");
        assertEquals("我的家庭媒体中心", saved);
        assertEquals("我的家庭媒体中心", service.title());
        assertEquals("我的家庭媒体中心", data.mapper(AppSettingMapper.class).findByKey(AppTitleService.KEY));
    }

    @Test
    @DisplayName("重启持久：新服务实例（缓存清空）从库读回已保存标题")
    void persistsAcrossRestart() {
        AppTitleService first = new AppTitleService(data);
        first.save("Hermitix HTPC Pro", "admin");
        // 模拟重启：同库新建实例（无内存缓存），必须读回库里的值而不是默认值
        AppTitleService restarted = new AppTitleService(data);
        assertEquals("Hermitix HTPC Pro", restarted.title());
    }

    @Test
    @DisplayName("覆盖写：第二次保存替换第一次")
    void overwriteOnSecondSave() {
        AppTitleService service = new AppTitleService(data);
        service.save("第一版", "admin");
        service.save("第二版", "admin");
        assertEquals("第二版", new AppTitleService(data).title());
    }

    @Test
    @DisplayName("校验：空/全空白拒绝（VALIDATION）")
    void emptyRejected() {
        AppTitleService service = new AppTitleService(data);
        ApiException blank = assertThrows(ApiException.class, () -> service.save("   ", "admin"));
        assertEquals(ErrorCode.VALIDATION, blank.code());
        ApiException nullTitle = assertThrows(ApiException.class, () -> service.save(null, "admin"));
        assertEquals(ErrorCode.VALIDATION, nullTitle.code());
        // 拒绝后不落库
        assertNull(data.mapper(AppSettingMapper.class).findByKey(AppTitleService.KEY));
    }

    @Test
    @DisplayName("校验：超 64 字符拒绝；边界 64 通过")
    void lengthBoundary() {
        AppTitleService service = new AppTitleService(data);
        ApiException tooLong = assertThrows(ApiException.class,
                () -> service.save("x".repeat(AppTitleService.MAX_LENGTH + 1), "admin"));
        assertEquals(ErrorCode.VALIDATION, tooLong.code());
        String max = "x".repeat(AppTitleService.MAX_LENGTH);
        assertEquals(max, service.save(max, "admin"));
        assertTrue(service.title().length() == AppTitleService.MAX_LENGTH);
    }

    @Test
    @DisplayName("actor 缺省回落 admin；updated_by 落库")
    void actorFallback() {
        AppTitleService service = new AppTitleService(data);
        service.save("品牌A", null);
        // updated_by 经 mapper 写入；findByKey 只回 value，用直查 SQL 验证审计字段
        assertEquals("admin", readUpdatedBy());
    }

    private String readUpdatedBy() {
        try (java.sql.Connection connection = data.dataSource().getConnection();
             java.sql.Statement statement = connection.createStatement();
             java.sql.ResultSet rs = statement.executeQuery(
                     "SELECT updated_by FROM app_settings WHERE setting_key = '" + AppTitleService.KEY + "'")) {
            return rs.next() ? rs.getString(1) : null;
        } catch (java.sql.SQLException failure) {
            throw new IllegalStateException(failure);
        }
    }
}
