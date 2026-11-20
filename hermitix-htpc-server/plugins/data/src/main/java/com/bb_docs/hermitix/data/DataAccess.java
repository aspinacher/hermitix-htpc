package com.bb_docs.hermitix.data;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.zaxxer.hikari.HikariDataSource;
import org.apache.ibatis.session.Configuration;
import org.apache.ibatis.session.SqlSessionFactory;
import org.flywaydb.core.api.output.MigrateResult;

import java.sql.Connection;
import java.util.Collection;
import java.util.function.Supplier;

/**
 * 数据访问门面：HikariCP 数据源 + 单例 SqlSessionFactory + 事务助手 + Flyway 编排（FP-C31~C33）。
 * start 即连通性校验（连接池就绪，01 §2.1），失败抛 ApiException INTERNAL 快速失败。
 */
public final class DataAccess implements com.bb_docs.hermitix.server.api.spi.DataAccess {

    private final HikariDataSource dataSource;

    private final SqlSessionFactory sqlSessionFactory;

    private final SqlTemplate sql;

    private DataAccess(HikariDataSource dataSource) {
        this.dataSource = dataSource;
        this.sqlSessionFactory = MyBatisFactory.singleton(dataSource);
        this.sql = new SqlTemplate(sqlSessionFactory);
    }

    public static DataAccess start(DataPluginConfig settings) {
        HikariDataSource created = DataSourceFactory.create(settings);
        try (Connection ignored = created.getConnection()) {
            // 空读一次：驱动缺失/库不可达立即失败（HikariCP 构造期不建连）
            return new DataAccess(created);
        } catch (Exception failure) {
            created.close();
            throw new ApiException(ErrorCode.INTERNAL,
                    "data-plugin: 数据源连接校验失败（jdbcUrl=" + settings.jdbcUrl() + "）："
                            + failure.getMessage(), failure);
        }
    }

    public HikariDataSource dataSource() {
        return dataSource;
    }

    public SqlSessionFactory sqlSessionFactory() {
        return sqlSessionFactory;
    }

    public SqlTemplate sql() {
        return sql;
    }

    public Configuration configuration() {
        return sqlSessionFactory.getConfiguration();
    }

    public void registerMappers(Collection<Class<?>> mapperClasses) {
        MyBatisFactory.registerMappers(sqlSessionFactory, mapperClasses);
    }

    public void assertMappersRegistered(Collection<Class<?>> declaredMappers) {
        MapperGuard.assertAllRegistered(configuration(), declaredMappers);
    }

    public MigrateResult migrate(Collection<String> locations) {
        return MigrationRunner.migrate(dataSource, locations);
    }

    public MigrateResult migrate(Collection<String> locations, String historyTable) {
        return MigrationRunner.migrate(dataSource, locations, historyTable, true);
    }

    /**
     * 取 mapper：方法级会话代理——每次调用开一个 autoCommit 会话、用完即关。
     * （修复子代理交付时指出的 use-after-close：早前实现返回已关 SqlSession 的 proxy，
     *  调用即 ExecutorException；此实现为 data-plugin 正式版，测试夹具的同名代理可退场。）
     */
    @Override
    public <T> T mapper(Class<T> mapperType) {
        return mapperType.cast(java.lang.reflect.Proxy.newProxyInstance(
                mapperType.getClassLoader(),
                new Class<?>[]{mapperType},
                (proxy, method, args) -> {
                    ClassLoader previous = Thread.currentThread().getContextClassLoader();
                    Thread.currentThread().setContextClassLoader(mapperType.getClassLoader());
                    try (org.apache.ibatis.session.SqlSession session = sqlSessionFactory.openSession(true)) {
                        Object result;
                        try {
                            result = method.invoke(session.getMapper(mapperType), args);
                        } catch (java.lang.reflect.InvocationTargetException wrapped) {
                            // 解包真实异常：否则调用方只看到 InvocationTargetException，cause 为 null 难定位
                            throw wrapped.getCause() != null ? wrapped.getCause() : wrapped;
                        }
                        return adaptPrimitive(method, result);
                    } finally {
                        Thread.currentThread().setContextClassLoader(previous);
                    }
                }));
    }

    /**
     * primitive 返回值适配：MyBatis 的 COUNT 等聚合返回包装类型（Long/Integer），
     * 而 mapper 接口声明 primitive（int/long）——JDK 代理要求返回值精确匹配，
     * 直接返回 Long 会抛 ClassCastException（表现为 InvocationTargetException，cause 为 null）。
     */
    private static Object adaptPrimitive(java.lang.reflect.Method method, Object result) {
        if (result == null) {
            Class<?> returnType = method.getReturnType();
            if (!returnType.isPrimitive()) {
                return null;
            }
            return returnType == boolean.class ? Boolean.FALSE
                    : returnType == char.class ? (char) 0
                    : returnType == double.class ? 0d
                    : returnType == float.class ? 0f
                    : returnType == long.class ? 0L : 0;
        }
        Class<?> returnType = method.getReturnType();
        if (!returnType.isPrimitive()) {
            return result;
        }
        // primitive 目标：严格按声明类型转换（MyBatis 聚合常返回 Long，接口可能声明 int/long）
        if (returnType == int.class) {
            return result instanceof Number number ? number.intValue() : 0;
        }
        if (returnType == long.class) {
            return result instanceof Number number ? number.longValue() : 0L;
        }
        if (returnType == short.class) {
            return result instanceof Number number ? number.shortValue() : (short) 0;
        }
        if (returnType == byte.class) {
            return result instanceof Number number ? number.byteValue() : (byte) 0;
        }
        if (returnType == double.class) {
            return result instanceof Number number ? number.doubleValue() : 0d;
        }
        if (returnType == float.class) {
            return result instanceof Number number ? number.floatValue() : 0f;
        }
        if (returnType == boolean.class) {
            return result instanceof Boolean bool ? bool : Boolean.FALSE;
        }
        if (returnType == char.class) {
            return result instanceof Character chr ? chr : (char) 0;
        }
        return result;
    }

    @Override
    public void inTx(Runnable body) {
        sql.inTx(body);
    }

    @Override
    public <T> T inTxReturning(Supplier<T> body) {
        return sql.inTxReturning(body);
    }

    @Override
    public void close() {
        MyBatisFactory.evict(dataSource);
        dataSource.close();
    }
}
