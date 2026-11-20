package com.bb_docs.hermitix.data;

import org.apache.ibatis.builder.xml.XMLMapperBuilder;
import org.apache.ibatis.mapping.Environment;
import org.apache.ibatis.session.Configuration;
import org.apache.ibatis.session.SqlSessionFactory;
import org.apache.ibatis.session.SqlSessionFactoryBuilder;
import org.apache.ibatis.transaction.jdbc.JdbcTransactionFactory;

import javax.sql.DataSource;
import java.util.Collection;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.Map;

/**
 * MyBatis SqlSessionFactory 工厂（FP-C31）。单例按 DataSource 身份缓存（全局单例，01 §7）；
 * Configuration + Environment("hermitix", JdbcTransactionFactory, dataSource)，mapUnderscoreToCamelCase=true。
 */
public final class MyBatisFactory {

    public static final String ENVIRONMENT_ID = "hermitix";

    private static final Map<DataSource, SqlSessionFactory> SINGLETONS =
            Collections.synchronizedMap(new IdentityHashMap<>());

    private MyBatisFactory() {
    }

    public static SqlSessionFactory create(DataSource dataSource) {
        Configuration configuration = new Configuration();
        configuration.setEnvironment(new Environment(ENVIRONMENT_ID, new JdbcTransactionFactory(), dataSource));
        configuration.setMapUnderscoreToCamelCase(true);
        return new SqlSessionFactoryBuilder().build(configuration);
    }

    public static SqlSessionFactory singleton(DataSource dataSource) {
        synchronized (SINGLETONS) {
            SqlSessionFactory existing = SINGLETONS.get(dataSource);
            if (existing == null) {
                existing = create(dataSource);
                SINGLETONS.put(dataSource, existing);
            }
            return existing;
        }
    }

    public static void evict(DataSource dataSource) {
        synchronized (SINGLETONS) {
            SINGLETONS.remove(dataSource);
        }
    }

    public static <T> void addMapper(SqlSessionFactory factory, Class<T> mapperClass) {
        factory.getConfiguration().addMapper(mapperClass);
    }

    public static void registerMappers(SqlSessionFactory factory, Collection<Class<?>> mapperClasses) {
        for (Class<?> mapper : mapperClasses) {
            addMapper(factory, mapper);
        }
    }

    /** 从 classpath 目录解析 mapper XML（插件 jar 内 mapper/，namespace=Mapper FQN，FP-C34）。 */
    public static void addMapperXml(SqlSessionFactory factory, String classpathLocation) {
        Configuration configuration = factory.getConfiguration();
        // Maven 打包后 classpath 形如 mapper/FooMapper.xml；由调用方保证 XML 位于 classpath 根
        try (java.io.InputStream stream = openResource(classpathLocation)) {
            if (stream == null) {
                throw new IllegalArgumentException("data-plugin: mapper XML 不存在: " + classpathLocation);
            }
            new XMLMapperBuilder(stream, configuration, classpathLocation, configuration.getSqlFragments())
                    .parse();
        } catch (java.io.IOException failure) {
            throw new IllegalStateException("data-plugin: 读取 mapper XML 失败: " + classpathLocation, failure);
        }
    }

    private static java.io.InputStream openResource(String location) {
        ClassLoader loader = Thread.currentThread().getContextClassLoader();
        java.io.InputStream stream = loader == null ? null : loader.getResourceAsStream(location);
        return stream == null ? MyBatisFactory.class.getClassLoader().getResourceAsStream(location) : stream;
    }
}
