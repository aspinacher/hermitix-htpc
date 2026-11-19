package com.bb_docs.hermitix.server.api.spi;

import org.flywaydb.core.api.output.MigrateResult;

import javax.sql.DataSource;
import java.util.Collection;
import java.util.function.Supplier;

/**
 * 数据访问 SPI（data-plugin 实现；业务插件经 ctx.service(DataAccess.class) 取用，01 §6/§7）。
 * 业务插件只写自己的 mapper 接口+XML+迁移，登记与迁移编排由本 SPI 统一。
 */
public interface DataAccess extends AutoCloseable {

    /** 登记本插件 mapper（含断言已注册，对应 media M-2 教训）。 */
    void registerMappers(Collection<Class<?>> mapperClasses);

    /** 启动断言：声明的 mapper 全部已注册，缺失即失败（ApiException INTERNAL）。 */
    void assertMappersRegistered(Collection<Class<?>> declaredMappers);

    /** Flyway 迁移（locations 支持多位置：平台+插件；history 表可按插件命名空间独立）。 */
    MigrateResult migrate(Collection<String> locations, String historyTable);

    /** 底层数据源（健康检查/池指标用；JDBC 标准类型）。 */
    DataSource dataSource();

    /** 取 mapper（会话开闭由实现管理；单次调用一个会话）。 */
    <T> T mapper(Class<T> mapperType);

    /** 事务（手动 commit/rollback 封装；虚拟线程安全）。 */
    void inTx(Runnable body);

    <T> T inTxReturning(Supplier<T> body);

    @Override
    void close();
}
