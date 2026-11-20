package com.bb_docs.hermitix.data;

import org.flywaydb.core.api.output.MigrateResult;

import java.util.List;
import java.util.UUID;

/** H2 内存库夹具：每个测试独立库名，不连 MySQL。 */
final class H2Support {

    private H2Support() {
    }

    static String uniqueTag() {
        return UUID.randomUUID().toString().replace("-", "");
    }

    static String memUrl(String tag) {
        return "jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1";
    }

    static DataPluginConfig settings(String jdbcUrl, String tag) {
        return new DataPluginConfig(
                jdbcUrl, "sa", "", null,
                "test-pool-" + tag,
                10,
                List.of("classpath:db/migration"),
                "flyway_schema_history_" + tag);
    }

    /** 仅建池（校验连通），未迁移未注册 mapper。 */
    static DataAccess raw(String tag) {
        return DataAccess.start(settings(memUrl(tag), tag));
    }

    /** 建池 + 注册 NoteMapper + 跑 V1 迁移（建 note 表）。 */
    static DataAccess migrated(String tag) {
        DataAccess access = raw(tag);
        access.registerMappers(List.of(NoteMapper.class));
        MigrateResult ignored = access.migrate(List.of("classpath:db/migration"), "flyway_schema_history_" + tag);
        return access;
    }
}
