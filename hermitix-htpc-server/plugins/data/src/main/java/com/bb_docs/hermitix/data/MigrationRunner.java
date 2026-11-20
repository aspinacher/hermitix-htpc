package com.bb_docs.hermitix.data;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.flywaydb.core.Flyway;
import org.flywaydb.core.api.configuration.FluentConfiguration;
import org.flywaydb.core.api.output.MigrateResult;

import javax.sql.DataSource;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Objects;

/**
 * Flyway 编排（FP-C33）：Flyway.configure(dataSource).locations(...).load().migrate()。
 * 支持多 locations（平台 + 插件）；baselineOnMigrate(true)；history 表可按命名空间独立（01 §7）。
 */
public final class MigrationRunner {

    public static final String DEFAULT_HISTORY_TABLE = "flyway_schema_history";

    private MigrationRunner() {
    }

    public static MigrateResult migrate(DataSource dataSource, Collection<String> locations) {
        return migrate(dataSource, locations, DEFAULT_HISTORY_TABLE, true);
    }

    public static MigrateResult migrate(DataSource dataSource, Collection<String> locations,
            String historyTable, boolean baselineOnMigrate) {
        Objects.requireNonNull(dataSource, "dataSource");
        List<String> resolved = new ArrayList<>();
        if (locations != null) {
            for (String location : locations) {
                if (location != null && !location.isBlank()) {
                    resolved.add(location.trim());
                }
            }
        }
        if (resolved.isEmpty()) {
            throw new ApiException(ErrorCode.INTERNAL, "data-plugin: Flyway locations 为空（至少一个 classpath:db/migration）");
        }
        // 显式传 TCCL 给 Flyway：classpath: 扫描按配置的加载器解析，
        // 不传则按宿主 app 加载器、看不到插件 jar/dir 里的迁移（P1-01 容器联调实测坑；Flyway13 API=configure(ClassLoader)）
        ClassLoader callerLoader = Thread.currentThread().getContextClassLoader();
        FluentConfiguration configuration = Flyway.configure(callerLoader)
                .dataSource(dataSource)
                .locations(resolved.toArray(new String[0]))
                .baselineOnMigrate(baselineOnMigrate)
                // baselineVersion=0：多插件共享 schema 时，后来者建 history 表会触发 baseline，
                // 默认 baseline 在 version 1 会把 V1 标记为已应用而跳过（P1-01 容器联调实测坑）
                .baselineVersion("0");
        if (historyTable != null && !historyTable.isBlank()) {
            configuration.table(historyTable.trim());
        }
        return configuration.load().migrate();
    }
}
