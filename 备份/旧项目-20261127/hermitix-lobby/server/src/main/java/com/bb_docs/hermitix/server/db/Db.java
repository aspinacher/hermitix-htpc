package com.bb_docs.hermitix.server.db;

import com.zaxxer.hikari.HikariConfig;
import com.zaxxer.hikari.HikariDataSource;
import org.apache.ibatis.mapping.Environment;
import org.apache.ibatis.session.Configuration;
import org.apache.ibatis.session.SqlSessionFactory;
import org.apache.ibatis.session.SqlSessionFactoryBuilder;
import org.apache.ibatis.transaction.jdbc.JdbcTransactionFactory;
import javax.sql.DataSource;

/// MyBatis SqlSessionFactory（程序化构建，HikariCP 数据源，无 XML 配置）。
public final class Db {
    private static volatile SqlSessionFactory factory;
    private static volatile HikariDataSource dataSource;

    private Db() {}

    public static synchronized void init(String url, String user, String password, boolean runFlyway) {
        if (factory != null) return;
        var cfg = new HikariConfig();
        cfg.setJdbcUrl(url);
        cfg.setUsername(user);
        cfg.setPassword(password);
        cfg.setMaximumPoolSize(16);
        cfg.setMinimumIdle(2);
        cfg.setPoolName("hermitix-lobby-pool");
        dataSource = new HikariDataSource(cfg);
        // Flyway 已移除（社区版不支持 MySQL 8.4）：schema 由 V1-V5 迁移在既有库中应用；
        // 新部署用 deploy/schema-init.sql 初始化。
        var configuration = new Configuration();
        configuration.setEnvironment(new Environment("hermitix", new JdbcTransactionFactory(), dataSource));
        configuration.setMapUnderscoreToCamelCase(true);
        factory = new org.apache.ibatis.session.SqlSessionFactoryBuilder().build(configuration);
    }

    public static SqlSessionFactory factory() {
        if (factory == null) throw new IllegalStateException("Db not initialized");
        return factory;
    }

    public static DataSource dataSource() { return dataSource; }

    /// 便捷执行：在自动提交会话中运行。
    public static <T> T inTx(java.util.function.Function<org.apache.ibatis.session.SqlSession, T> work) {
        try (var session = factory().openSession(false)) {
            try {
                T result = work.apply(session);
                session.commit();
                return result;
            } catch (RuntimeException e) {
                session.rollback();
                throw e;
            }
        }
    }
}
