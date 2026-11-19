package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.lobby.mapper.JsonTextTypeHandler;
import com.zaxxer.hikari.HikariConfig;
import com.zaxxer.hikari.HikariDataSource;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;

import javax.sql.DataSource;
import java.sql.Connection;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.sql.Statement;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * JSON 列读写契约探测（dialect 记录用例，H2 单跑；MySQL 行为见 JsonTextTypeHandler 注释）：
 * - H2 2.x 的 getString 对 JSON 列按 JSON_QUOTE 语义返回「外层加引号、内层转义」的串；
 * - JsonTextTypeHandler.normalize 解包还原为 JSON 文本，MySQL Connector/J 原样返回不受影响；
 * - 探测确认禁用 CAST(... AS CHAR(n))（H2 补齐到 n）与 CAST(... AS CHAR)（MySQL 默认 CHAR(30) 截断）。
 */
class JsonColumnProbeTest {

    private HikariDataSource dataSource;

    private DataSource fresh() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        HikariConfig config = new HikariConfig();
        config.setJdbcUrl("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1");
        config.setUsername("sa");
        config.setPassword("");
        config.setMaximumPoolSize(4);
        dataSource = new HikariDataSource(config);
        return dataSource;
    }

    @AfterEach
    void tearDown() {
        if (dataSource != null) {
            dataSource.close();
        }
    }

    @Test
    void jsonColumnRoundTripThroughTypeHandler() throws Exception {
        DataSource ds = fresh();
        try (Connection c = ds.getConnection(); Statement st = c.createStatement()) {
            st.executeUpdate("CREATE TABLE probe (id BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY, payload JSON NULL)");
        }
        StringBuilder big = new StringBuilder();
        for (int i = 0; i < 400; i++) {
            big.append("padpadpad").append(i).append('_');
        }
        String payload = "{\"summary\":\"" + big + "\",\"flag\":true}";
        assertTrue(payload.length() > 3800, "构造 >3800 字符 payload");
        try (Connection c = ds.getConnection();
             PreparedStatement ps = c.prepareStatement("INSERT INTO probe (payload) VALUES (?)")) {
            ps.setString(1, payload);
            ps.executeUpdate();
        }
        try (Connection c = ds.getConnection(); Statement st = c.createStatement();
             ResultSet rs = st.executeQuery("SELECT payload FROM probe")) {
            assertTrue(rs.next(), "有行");
            assertEquals(payload, JsonTextTypeHandler.normalize(rs.getString(1)),
                    "H2 JSON_QUOTE 形态经 normalize 还原为 JSON 长文本");
            assertTrue(rs.getString(1).startsWith("\""), "H2 原生 getString 确实为加引号形态（探测断言）");
        }
    }
}
