package com.bb_docs.hermitix.lobby.mapper;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.apache.ibatis.type.BaseTypeHandler;
import org.apache.ibatis.type.JdbcType;

import java.sql.CallableStatement;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.sql.SQLException;

/**
 * JSON 列（payload JSON NOT NULL/NULL）的方言中立读写处理器：
 * - 写：原样 setString（payload 恒由 Jackson 序列化，MySQL/H2 均接受 JSON 字符串字面量）；
 * - 读：MySQL Connector/J 的 getString 直接返回 JSON 文本；
 *       H2 2.x 的 getString 按 JSON_QUOTE 语义返回「外层加引号、内层转义」的串，需解包还原为 JSON 文本。
 * 判定启发式仅一条：读回文本以 " 起并以 " 收且长度为 JSON 串时按 JSON 字符串解转义；本插件所有 payload 均为 JSON 对象（{ 开头），不受误伤。
 * 用法（mapper XML）：#{entry.payload,typeHandler=...JsonTextTypeHandler} / <result ... typeHandler="...JsonTextTypeHandler"/>。
 */
public final class JsonTextTypeHandler extends BaseTypeHandler<String> {

    private static final ObjectMapper JSON = new ObjectMapper();

    /** 归一化：H2 的 JSON_QUOTE 形态解包为 JSON 文本；MySQL 原样返回。 */
    public static String normalize(String raw) {
        if (raw == null || raw.length() < 2) {
            return raw;
        }
        if (raw.charAt(0) != '"' || raw.charAt(raw.length() - 1) != '"') {
            return raw;
        }
        try {
            JsonNode node = JSON.readTree(raw);
            return node.isTextual() ? node.asText() : raw;
        } catch (Exception notQuotedJson) {
            return raw;
        }
    }

    @Override
    public void setNonNullParameter(PreparedStatement ps, int i, String parameter, JdbcType jdbcType)
            throws SQLException {
        ps.setString(i, parameter);
    }

    @Override
    public String getNullableResult(ResultSet rs, String columnName) throws SQLException {
        return normalize(rs.getString(columnName));
    }

    @Override
    public String getNullableResult(ResultSet rs, int columnIndex) throws SQLException {
        return normalize(rs.getString(columnIndex));
    }

    @Override
    public String getNullableResult(CallableStatement cs, int columnIndex) throws SQLException {
        return normalize(cs.getString(columnIndex));
    }
}
