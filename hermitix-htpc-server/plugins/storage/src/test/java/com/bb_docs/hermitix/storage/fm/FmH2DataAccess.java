package com.bb_docs.hermitix.storage.fm;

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
import java.util.UUID;
import java.util.function.Supplier;

/**
 * FM test data fixture: H2 (MODE=MySQL) + production mapper XML + real Flyway migrations
 * (V1 storage_profile + V2 fm_recycle). Same pattern as StorageH2DataAccess / MediaH2DataAccess
 * (each plugin keeps its own copy; cross-package-private access is deliberately avoided).
 */
final class FmH2DataAccess implements DataAccess {

    static final String MIGRATION_LOCATION = "classpath:db/migration";
    static final String HISTORY_TABLE = "flyway_schema_history_storage_fm_test";

    private final HikariDataSource dataSource;
    private final SqlSessionFactory factory;

    private FmH2DataAccess(String tag) {
        HikariConfig config = new HikariConfig();
        config.setJdbcUrl("jdbc:h2:mem:" + tag + ";MODE=MySQL;DB_CLOSE_DELAY=-1");
        config.setUsername("sa");
        config.setPassword("");
        config.setMaximumPoolSize(4);
        config.setPoolName("fm-test-" + tag);
        this.dataSource = new HikariDataSource(config);
        try (Connection ignored = this.dataSource.getConnection()) {
            Configuration configuration = new Configuration();
            configuration.setEnvironment(new Environment("fm-test", new JdbcTransactionFactory(), this.dataSource));
            configuration.setMapUnderscoreToCamelCase(true);
            this.factory = new SqlSessionFactoryBuilder().build(configuration);
        } catch (Exception failure) {
            this.dataSource.close();
            throw new IllegalStateException("H2 test data source init failed", failure);
        }
    }

    static FmH2DataAccess start() {
        return new FmH2DataAccess(UUID.randomUUID().toString().replace("-", ""));
    }

    @Override
    public void registerMappers(Collection<Class<?>> mapperClasses) {
        for (Class<?> mapper : mapperClasses) {
            factory.getConfiguration().addMapper(mapper);
        }
    }

    @Override
    public void assertMappersRegistered(Collection<Class<?>> declaredMappers) {
        java.util.List<String> missing = declaredMappers.stream()
                .filter(m -> !factory.getConfiguration().hasMapper(m))
                .map(Class::getName)
                .toList();
        if (!missing.isEmpty()) {
            throw new IllegalStateException("storage-plugin: missing mappers: " + String.join(", ", missing));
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
