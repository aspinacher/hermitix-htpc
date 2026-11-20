package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.zaxxer.hikari.HikariConfig;
import com.zaxxer.hikari.HikariDataSource;
import org.apache.ibatis.mapping.Environment;
import org.apache.ibatis.session.Configuration;
import org.apache.ibatis.session.SqlSession;
import org.apache.ibatis.session.SqlSessionFactory;
import org.apache.ibatis.session.SqlSessionFactoryBuilder;
import org.apache.ibatis.transaction.jdbc.JdbcTransactionFactory;
import org.flywaydb.core.Flyway;
import org.flywaydb.core.api.MigrationVersion;
import org.flywaydb.core.api.output.MigrateResult;

import javax.sql.DataSource;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Proxy;
import java.sql.Connection;
import java.util.Collection;
import java.util.List;
import java.util.UUID;
import java.util.function.Supplier;

/**
 * media-plugin 测试夹具：H2 内存库 + 真实 MyBatis mapper XML + Flyway 迁移。
 *
 * <p>要点：
 * <ul>
 *   <li>只连 H2（{@code MODE=MySQL}），绝不连真实 MySQL / S3；每个测试独立库名。</li>
 *   <li>mapper XML 与生产同包同路径（{@code src/main/resources/com/bb_docs/hermitix/media/mapper}），
 *       MyBatis 按接口全限定名自动加载，因此测的是生产 SQL 而非复制的 SQL。</li>
 *   <li>mapper 调用「每次方法调用开/关一个 autoCommit 会话」，对齐 data-plugin 的 SPI 语义。</li>
 * </ul>
 */
final class MediaH2DataAccess implements DataAccess {

    /** media 迁移目录（与生产一致；V1~V6 在 H2 MySQL 模式下均可执行）。 */
    static final String MIGRATION_LOCATION = "classpath:db/migration";
    /** 测试专用 Flyway history 表名，避免与其它插件/环境冲突。 */
    static final String HISTORY_TABLE = "flyway_schema_history_media_test";

    private final HikariDataSource dataSource;
    private final SqlSessionFactory factory;

    private MediaH2DataAccess(String tag) {
        HikariConfig config = new HikariConfig();
        config.setJdbcUrl("jdbc:h2:mem:" + tag + ";MODE=MySQL;DB_CLOSE_DELAY=-1");
        config.setUsername("sa");
        config.setPassword("");
        config.setMaximumPoolSize(4);
        config.setPoolName("media-test-" + tag);
        this.dataSource = new HikariDataSource(config);
        try (Connection ignored = this.dataSource.getConnection()) {
            Configuration configuration = new Configuration();
            configuration.setEnvironment(new Environment("media-test", new JdbcTransactionFactory(), this.dataSource));
            configuration.setMapUnderscoreToCamelCase(true);
            this.factory = new SqlSessionFactoryBuilder().build(configuration);
        } catch (Exception failure) {
            this.dataSource.close();
            throw new IllegalStateException("H2 测试数据源初始化失败", failure);
        }
    }

    /** 新建独立 H2 库（库名随机，互不干扰）。 */
    static MediaH2DataAccess start() {
        return new MediaH2DataAccess(UUID.randomUUID().toString().replace("-", ""));
    }

    @Override
    public void registerMappers(Collection<Class<?>> mapperClasses) {
        for (Class<?> mapper : mapperClasses) {
            factory.getConfiguration().addMapper(mapper);
        }
    }

    @Override
    public void assertMappersRegistered(Collection<Class<?>> declaredMappers) {
        List<String> missing = declaredMappers.stream()
                .filter(m -> !factory.getConfiguration().hasMapper(m))
                .map(Class::getName)
                .toList();
        if (!missing.isEmpty()) {
            throw new IllegalStateException("media-plugin: 以下 mapper 未注册: " + String.join(", ", missing));
        }
    }

    @Override
    public MigrateResult migrate(Collection<String> locations, String historyTable) {
        return Flyway.configure()
                .dataSource(dataSource)
                .locations(locations.toArray(new String[0]))
                .baselineOnMigrate(true)
                .baselineVersion(MigrationVersion.fromVersion("0"))
                .table(historyTable)
                .load()
                .migrate();
    }

    @Override
    public DataSource dataSource() {
        return dataSource;
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T> T mapper(Class<T> mapperType) {
        return (T) Proxy.newProxyInstance(mapperType.getClassLoader(), new Class<?>[]{mapperType},
                (proxy, method, args) -> {
                    try (SqlSession session = factory.openSession(true)) {
                        Object mapper = session.getMapper(mapperType);
                        try {
                            return method.invoke(mapper, args);
                        } catch (InvocationTargetException failure) {
                            throw failure.getCause() != null ? failure.getCause() : failure;
                        }
                    }
                });
    }

    @Override
    public void inTx(Runnable body) {
        try (SqlSession session = factory.openSession(false)) {
            try {
                body.run();
                session.commit();
            } catch (RuntimeException failure) {
                session.rollback();
                throw failure;
            }
        }
    }

    @Override
    public <T> T inTxReturning(Supplier<T> body) {
        try (SqlSession session = factory.openSession(false)) {
            try {
                T result = body.get();
                session.commit();
                return result;
            } catch (RuntimeException failure) {
                session.rollback();
                throw failure;
            }
        }
    }

    @Override
    public void close() {
        dataSource.close();
    }
}
