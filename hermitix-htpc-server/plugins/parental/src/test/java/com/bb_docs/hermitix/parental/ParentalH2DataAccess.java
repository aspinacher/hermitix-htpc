package com.bb_docs.hermitix.parental;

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
import java.sql.Statement;
import java.util.Collection;
import java.util.List;
import java.util.UUID;
import java.util.function.Supplier;
/**
 * parental-plugin 测试夹具：H2（MODE=MySQL）+ 生产 mapper XML + Flyway 真实迁移
 * （notification/vision H2 夹具同款）。

 * <p>差异点：V2 权限种子写 auth 的 permissions/role_permissions 表（生产=auth-plugin 先启动建表，
 * Plugin-Dependencies=auth-plugin 保证启动序）；本夹具在迁移前预建同构三表（roles/permissions/
 * role_permissions，admin/user 角色种子）——夹具简化：不建 auth 的外键（全局零外键断言保持干净，
 * 种子 INSERT 行为不受影响，登记偏差）。</p>
 */
final class ParentalH2DataAccess implements DataAccess {

    static final String MIGRATION_LOCATION = "classpath:db/migration";
    static final String HISTORY_TABLE = "flyway_schema_history_parental_test";

    private final HikariDataSource dataSource;
    private final SqlSessionFactory factory;

    private ParentalH2DataAccess(String tag) {
        HikariConfig config = new HikariConfig();
        config.setJdbcUrl("jdbc:h2:mem:" + tag + ";MODE=MySQL;DB_CLOSE_DELAY=-1");
        config.setUsername("sa");
        config.setPassword("");
        config.setMaximumPoolSize(4);
        config.setPoolName("parental-test-" + tag);
        this.dataSource = new HikariDataSource(config);
        try (Connection ignored = this.dataSource.getConnection()) {
            Configuration configuration = new Configuration();
            configuration.setEnvironment(new Environment("parental-test", new JdbcTransactionFactory(), this.dataSource));
            configuration.setMapUnderscoreToCamelCase(true);
            this.factory = new SqlSessionFactoryBuilder().build(configuration);
        } catch (Exception failure) {
            this.dataSource.close();
            throw new IllegalStateException("H2 测试数据源初始化失败", failure);
        }
    }

    static ParentalH2DataAccess start() {
        return new ParentalH2DataAccess(UUID.randomUUID().toString().replace("-", ""));
    }
    /** V2 权限种子前置：auth 同构三表 + 角色种子（迁移前调用；形态照 auth V1 子集，无外键）。 */
    void ensureAuthPermissionTables() {
        try (Connection conn = dataSource.getConnection(); Statement st = conn.createStatement()) {
            st.execute("CREATE TABLE IF NOT EXISTS roles (name VARCHAR(64) NOT NULL PRIMARY KEY, description VARCHAR(255))");
            st.execute("CREATE TABLE IF NOT EXISTS permissions (name VARCHAR(128) NOT NULL PRIMARY KEY, description VARCHAR(255))");
            st.execute("CREATE TABLE IF NOT EXISTS role_permissions (role_name VARCHAR(64) NOT NULL, permission_name VARCHAR(128) NOT NULL, PRIMARY KEY (role_name, permission_name))");
            st.execute("INSERT IGNORE INTO roles (name, description) VALUES ('admin', '管理员')");
            st.execute("INSERT IGNORE INTO roles (name, description) VALUES ('user', '普通用户')");
        } catch (Exception failure) {
            throw new IllegalStateException("auth 权限表预建失败", failure);
        }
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
            throw new IllegalStateException("parental-plugin: 以下 mapper 未注册: " + String.join(", ", missing));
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
