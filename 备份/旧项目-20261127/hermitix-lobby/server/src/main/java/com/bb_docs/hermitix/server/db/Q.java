package com.bb_docs.hermitix.server.db;

import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.sql.ResultSetMetaData;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.apache.ibatis.session.SqlSession;

/// JDBC 查询封装（在 MyBatis SqlSession 的事务边界内执行）：
/// - one/list/exec 三原语，? 占位符，varargs 传参
/// - MyBatis SqlSession 提供连接获取与事务提交（openSession(false) + 手动 commit）
public final class Q {
    private Q() {}

    /// SELECT 单行 → Map（列名→值，小写列名）；无行返回 null。
    public static Map<String, Object> one(SqlSession s, String sql, Object... args) {
        List<Map<String, Object>> rows = list(s, sql, args);
        return rows.isEmpty() ? null : rows.get(0);
    }

    /// SELECT 多行。
    public static List<Map<String, Object>> list(SqlSession s, String sql, Object... args) {
        try {
            var conn = s.getConnection();
            try (PreparedStatement ps = conn.prepareStatement(sql)) {
                for (int i = 0; i < args.length; i++) {
                    ps.setObject(i + 1, args[i]);
                }
                try (ResultSet rs = ps.executeQuery()) {
                    var meta = rs.getMetaData();
                    int cols = meta.getColumnCount();
                    var out = new ArrayList<Map<String, Object>>();
                    while (rs.next()) {
                        var row = new LinkedHashMap<String, Object>();
                        for (int c = 1; c <= cols; c++) {
                            row.put(meta.getColumnLabel(c).toLowerCase(), rs.getObject(c));
                        }
                        out.add(row);
                    }
                    return out;
                }
            }
        } catch (Exception e) {
            throw new RuntimeException("query failed: " + e.getMessage(), e);
        }
    }

    /// INSERT/UPDATE/DELETE，返回受影响行数。
    public static int exec(SqlSession s, String sql, Object... args) {
        try {
            var conn = s.getConnection();
            try (PreparedStatement ps = conn.prepareStatement(sql)) {
                for (int i = 0; i < args.length; i++) {
                    ps.setObject(i + 1, args[i]);
                }
                return ps.executeUpdate();
            }
        } catch (Exception e) {
            throw new RuntimeException("exec failed: " + e.getMessage(), e);
        }
    }
}
