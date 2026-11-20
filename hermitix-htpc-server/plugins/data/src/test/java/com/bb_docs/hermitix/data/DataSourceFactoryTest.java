package com.bb_docs.hermitix.data;

import com.zaxxer.hikari.HikariDataSource;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** HikariCP 参数：保守默认值与显式覆盖。 */
class DataSourceFactoryTest {

    @Test
    @DisplayName("保守默认值：maximumPoolSize=10、poolName=hermitix-data、connectionTimeout=30s")
    void conservativeDefaults() {
        HikariDataSource ds = DataSourceFactory.create(
                H2Support.memUrl(H2Support.uniqueTag()), null, null, null, null,
                DataSourceFactory.DEFAULT_MAX_POOL_SIZE);
        try {
            assertEquals(10, ds.getMaximumPoolSize());
            assertEquals("hermitix-data", ds.getPoolName());
            assertEquals(30_000L, ds.getConnectionTimeout());
            assertTrue(ds.getJdbcUrl().startsWith("jdbc:h2:mem:"), ds.getJdbcUrl());
            assertTrue(ds.isRunning());
        } finally {
            ds.close();
        }
    }

    @Test
    @DisplayName("显式覆盖：poolName/maximumPoolSize/driver/username 生效且可建连")
    void explicitOverrides() throws Exception {
        String tag = H2Support.uniqueTag();
        HikariDataSource ds = DataSourceFactory.create(
                H2Support.memUrl(tag), "sa", "", "org.h2.Driver", "custom-pool", 3);
        try {
            assertEquals(3, ds.getMaximumPoolSize());
            assertEquals("custom-pool", ds.getPoolName());
            assertEquals("org.h2.Driver", ds.getDriverClassName());
            assertEquals("sa", ds.getUsername());
            try (Connection c = ds.getConnection()) {
                assertNotNull(c);
            }
        } finally {
            ds.close();
        }
    }

    @Test
    @DisplayName("非法参数：jdbcUrl 空白、maximumPoolSize<1 均快速失败")
    void invalidArgumentsRejected() {
        String url = H2Support.memUrl(H2Support.uniqueTag());
        assertThrows(IllegalArgumentException.class,
                () -> DataSourceFactory.create("   ", null, null, null, null, 10));
        assertThrows(IllegalArgumentException.class,
                () -> DataSourceFactory.create(null, null, null, null, null, 10));
        assertThrows(IllegalArgumentException.class,
                () -> DataSourceFactory.create(url, null, null, null, null, 0));
        assertThrows(IllegalArgumentException.class,
                () -> DataSourceFactory.create(url, null, null, null, null, -1));
    }

    @Test
    @DisplayName("DataPluginConfig.of 同样走保守默认值路径")
    void configRecordDrivesFactory() {
        HikariDataSource ds = DataSourceFactory.create(
                DataPluginConfig.of(H2Support.memUrl(H2Support.uniqueTag())));
        try {
            assertEquals(10, ds.getMaximumPoolSize());
            assertEquals("hermitix-data", ds.getPoolName());
        } finally {
            ds.close();
        }
    }
}
