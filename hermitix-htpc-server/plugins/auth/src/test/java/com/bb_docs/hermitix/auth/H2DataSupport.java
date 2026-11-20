package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.zaxxer.hikari.HikariConfig;
import com.zaxxer.hikari.HikariDataSource;
import org.apache.ibatis.builder.xml.XMLMapperBuilder;
import org.apache.ibatis.mapping.Environment;
import org.apache.ibatis.session.Configuration;
import org.apache.ibatis.session.SqlSession;
import org.apache.ibatis.session.SqlSessionFactory;
import org.apache.ibatis.session.SqlSessionFactoryBuilder;
import org.apache.ibatis.transaction.jdbc.JdbcTransactionFactory;
import org.flywaydb.core.Flyway;

import javax.sql.DataSource;
import java.sql.Connection;
import java.util.ArrayList;
import java.util.Collection;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Proxy;
import java.util.List;
import java.util.function.Supplier;
import java.util.UUID;

/**
 * 测试用 DataAccess 实现：H2 内存库 + HikariCP + 单 SqlSessionFactory + Flyway（对齐 data-plugin 运行时语义，
 * SP I 契约见 server-api spi.DataAccess）。每测试独立库名，不连 MySQL。
 */
final class H2DataSupport {

    private H2DataSupport() {
    }

    static String uniqueTag() {
        return UUID.randomUUID().toString().replace("-", "");
    }

    static String memUrl(String tag) {
        return "jdbc:h2:mem:" + tag + ";MODE=MySQL;DB_CLOSE_DELAY=-1";
    }

    /** 建池 + 迁移 auth schema（建表+种子） + 注册全部 mapper。 */
    /** 仅建池（不注册 mapper、不迁移）：供 AuthPlugin.start 全流程（注册→断言→迁移）的启动测试。 */
    static TestDataAccess rawMigrated(String tag) {
        return new TestDataAccess(memUrl(tag), tag);
    }

    static TestDataAccess migrated(String tag) {
        TestDataAccess access = new TestDataAccess(memUrl(tag), tag);
        access.registerMappers(AuthMappers.all());
        access.migrate(List.of("classpath:db/migration"), "flyway_schema_history_" + tag);
        return access;
    }

    /** 建池 + 迁移，但只注册给定 mapper（用于注册缺失断言反例）。 */
    static TestDataAccess migratedWith(String tag, Collection<Class<?>> mappers) {
        TestDataAccess access = new TestDataAccess(memUrl(tag), tag);
        access.registerMappers(mappers);
        access.migrate(List.of("classpath:db/migration"), "flyway_schema_history_" + tag);
        return access;
    }

    static final class TestDataAccess implements DataAccess {

        private final HikariDataSource dataSource;
        private final SqlSessionFactory factory;
        private final String tag;

        private TestDataAccess(String jdbcUrl, String tag) {
            this.tag = tag;
            HikariConfig config = new HikariConfig();
            config.setJdbcUrl(jdbcUrl);
            config.setUsername("sa");
            config.setPassword("");
            config.setMaximumPoolSize(8);
            config.setPoolName("auth-test-" + tag);
            this.dataSource = new HikariDataSource(config);
            try (Connection ignored = dataSource.getConnection()) {
                this.factory = buildFactory(dataSource);
            } catch (Exception failure) {
                dataSource.close();
                throw new IllegalStateException("H2 测试数据源初始化失败", failure);
            }
        }

        private static SqlSessionFactory buildFactory(DataSource ds) {
            Configuration configuration = new Configuration();
            configuration.setEnvironment(new Environment("hermitix-test", new JdbcTransactionFactory(), ds));
            configuration.setMapUnderscoreToCamelCase(true);
            return new SqlSessionFactoryBuilder().build(configuration);
        }

        @Override
        public void registerMappers(Collection<Class<?>> mapperClasses) {
            for (Class<?> mapper : mapperClasses) {
                factory.getConfiguration().addMapper(mapper);
            }
        }

        @Override
        public void assertMappersRegistered(Collection<Class<?>> declaredMappers) {
            List<String> missing = new ArrayList<>();
            for (Class<?> mapper : declaredMappers) {
                if (!factory.getConfiguration().hasMapper(mapper)) {
                    missing.add(mapper.getName());
                }
            }
            if (!missing.isEmpty()) {
                throw new ApiException(ErrorCode.INTERNAL, "auth-plugin: 以下 mapper 未注册（须在启动期 addMapper）："
                        + String.join(", ", missing));
            }
        }

        @Override
        public org.flywaydb.core.api.output.MigrateResult migrate(Collection<String> locations, String historyTable) {
            return Flyway.configure()
                    .dataSource(dataSource)
                    .locations(locations.toArray(new String[0]))
                    .baselineOnMigrate(true)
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
            // 单次调用一个会话：proxy 每次方法调用开/关 autoCommit 会话，方法返回即归还连接。
            // （data-plugin 现役 DataAccess.mapper() 返回关会话后的 proxy 有 latent use-after-close，
            //   已列入交付疑点报主代理；本夹具先行按正确语义实现。）
            return (T) Proxy.newProxyInstance(mapperType.getClassLoader(), new Class<?>[] {mapperType},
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

        String tag() {
            return tag;
        }
    }
}
