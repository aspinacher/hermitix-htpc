package com.bb_docs.hermitix.media.db;

import com.bb_docs.hermitix.media.config.AppConfig;
import com.bb_docs.hermitix.media.db.mapper.CategoryMapper;
import com.bb_docs.hermitix.media.db.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.db.mapper.MediaLibraryMapper;
import com.bb_docs.hermitix.media.db.mapper.MediaMetadataMapper;
import com.bb_docs.hermitix.media.db.mapper.PlaybackMapper;
import com.bb_docs.hermitix.media.db.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.db.mapper.TranscodeProfileMapper;
import org.apache.ibatis.builder.xml.XMLConfigBuilder;
import org.apache.ibatis.datasource.pooled.PooledDataSource;
import org.apache.ibatis.session.ExecutorType;
import org.apache.ibatis.io.Resources;
import org.apache.ibatis.mapping.Environment;
import org.apache.ibatis.session.Configuration;
import org.apache.ibatis.session.SqlSession;
import org.apache.ibatis.session.SqlSessionFactory;
import org.apache.ibatis.session.SqlSessionFactoryBuilder;
import org.apache.ibatis.transaction.jdbc.JdbcTransactionFactory;
import org.flywaydb.core.Flyway;

import java.io.InputStream;
import java.util.function.Consumer;
import java.util.function.Function;

/**
 * MyBatis 基础设施：内置连接池（PooledDataSource）+ Flyway 迁移 + 会话助手。
 * 不依赖任何外部 Web/ORM 框架。
 */
public final class MyBatisFactory {

    private static final org.slf4j.Logger log = org.slf4j.LoggerFactory.getLogger(MyBatisFactory.class);
    /** 启动阶段数据库迁移的最大尝试次数 */
    private static final int DB_START_MAX_ATTEMPTS = 10;
    /** 两次尝试之间的间隔（毫秒），给容器编排下的 MySQL 初始化留时间 */
    private static final long DB_START_RETRY_MILLIS = 6_000L;

    private final AppConfig cfg;
    private final PooledDataSource dataSource;
    private final SqlSessionFactory sessionFactory;

    public MyBatisFactory(AppConfig cfg) {
        this.cfg = cfg;

        this.dataSource = new PooledDataSource();
        dataSource.setDriver("com.mysql.cj.jdbc.Driver");
        dataSource.setUrl(cfg.dbUrl());
        dataSource.setUsername(cfg.dbUser());
        dataSource.setPassword(cfg.dbPass());
        dataSource.setPoolMaximumActiveConnections(cfg.dbPoolMaxActive());
        dataSource.setPoolMaximumIdleConnections(cfg.dbPoolMaxIdle());
        dataSource.setPoolTimeToWait(10_000);
        dataSource.setPoolPingEnabled(true);
        dataSource.setPoolPingQuery("SELECT 1");
        dataSource.setPoolPingConnectionsNotUsedFor(cfg.dbPoolPingQuerySeconds() * 1000);

        // 数据库版本管理（Flyway，非 Spring）
        migrate(dataSource);

        Configuration conf;
        try (InputStream in = Resources.getResourceAsStream("mybatis-config.xml")) {
            conf = new SqlSessionFactoryBuilder().build(in).getConfiguration();
        } catch (Exception e) {
            conf = new Configuration();
        }
        conf.setEnvironment(new Environment("hermitix", new JdbcTransactionFactory(), dataSource));
        conf.setMapUnderscoreToCamelCase(true);
        conf.addMapper(MediaItemMapper.class);
        conf.addMapper(MediaMetadataMapper.class);
        conf.addMapper(MediaLibraryMapper.class);
        conf.addMapper(CategoryMapper.class);
        conf.addMapper(TranscodeMapper.class);
        conf.addMapper(TranscodeProfileMapper.class);
        conf.addMapper(PlaybackMapper.class);

        this.sessionFactory = new SqlSessionFactoryBuilder().build(conf);
    }

    /**
     * 执行数据库迁移。
     *
     * <p>启动阶段数据库可能尚未就绪（容器编排下 MySQL 初始化有延迟），
     * 因此带有限次重试；仍失败才抛出，避免把短暂的连接抖动当成致命错误。
     */
    private void migrate(PooledDataSource ds) {
        Flyway flyway = Flyway.configure()
                .dataSource(ds)
                .locations("classpath:db/migration")
                .baselineOnMigrate(true)
                .load();
        Exception last = null;
        for (int attempt = 1; attempt <= DB_START_MAX_ATTEMPTS; attempt++) {
            try {
                flyway.migrate();
                if (attempt > 1) {
                    log.info("Flyway 在第 {} 次尝试后完成迁移", attempt);
                }
                return;
            } catch (Exception e) {
                last = e;
                log.warn("数据库迁移失败（第 {}/{} 次尝试）：{}", attempt, DB_START_MAX_ATTEMPTS, e.getMessage());
                if (attempt < DB_START_MAX_ATTEMPTS) {
                    try {
                        Thread.sleep(DB_START_RETRY_MILLIS);
                    } catch (InterruptedException ie) {
                        Thread.currentThread().interrupt();
                        throw e;
                    }
                }
            }
        }
        throw new IllegalStateException("数据库迁移失败（已重试 " + DB_START_MAX_ATTEMPTS + " 次）: " + last, last);
    }

    public AppConfig config() { return cfg; }

    public SqlSessionFactory factory() { return sessionFactory; }

    public PooledDataSource dataSource() { return dataSource; }

    /** 只读事务 */
    public <R> R query(Function<SqlSession, R> fn) {
        try (SqlSession s = sessionFactory.openSession()) {
            return fn.apply(s);
        }
    }

    /** 写事务：异常自动回滚 */
    public void tx(Consumer<SqlSession> fn) {
        try (SqlSession s = sessionFactory.openSession(false)) {
            fn.accept(s);
            s.commit();
        }
    }

    /** 带返回值的写事务：异常自动回滚（任务原子认领等场景）；与 void tx 不同名以避免 lambda 重载歧义 */
    public <R> R txReturning(Function<SqlSession, R> fn) {
        try (SqlSession s = sessionFactory.openSession(false)) {
            R result = fn.apply(s);
            s.commit();
            return result;
        }
    }

    /**
     * 批量写事务：BATCH 执行器把多条语句攒成 JDBC batch，一次网络往返提交。
     * 用于库扫描等万级行写入，逐行 tx 会产生 2N 次往返成为瓶颈。
     */
    public void batch(Consumer<SqlSession> fn) {
        try (SqlSession s = sessionFactory.openSession(ExecutorType.BATCH, false)) {
            fn.accept(s);
            s.commit();
        }
    }

    public <M> M mapper(SqlSession s, Class<M> type) {
        return s.getMapper(type);
    }

    public void close() {
        try {
            sessionFactory.getConfiguration().getEnvironment().getDataSource();
        } catch (Exception ignored) {
            // ignore
        }
        dataSource.forceCloseAll();
    }
}