package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.util.Map;

/** auth 健康探针：库可达性（revoked_tokens 计数）+ 撤销表规模指标（health-plugin 聚合，宿主 /health 暴露）。 */
final class AuthHealthCheck implements HealthCheck {

    private final DataAccess data;

    AuthHealthCheck(DataAccess data) {
        this.data = data;
    }

    @Override
    public String name() {
        return "auth";
    }

    @Override
    public HealthResult check() {
        try (var ignored = data.dataSource().getConnection()) {
            long revoked = data.mapper(com.bb_docs.hermitix.auth.mapper.RevokedTokenMapper.class).countRevoked();
            return new HealthResult(State.UP, "auth ok", Map.of("revokedTokens", revoked));
        } catch (Exception failure) {
            return HealthResult.down("auth 数据源不可用: " + failure.getMessage());
        }
    }
}
