package com.bb_docs.hermitix.server.web;

import com.bb_docs.hermitix.server.db.Devices;
import com.bb_docs.hermitix.server.db.RefreshTokens;
import com.bb_docs.hermitix.server.http.ApiException;
import com.bb_docs.hermitix.server.http.Ctx;
import java.util.List;
import java.util.Map;

/// 设备列表与吊销。
public final class DeviceRoutes {
    private DeviceRoutes() {}

    public static void list(Ctx ctx) {
        String userId = ctx.attr("userId", String.class);
        var devices = Devices.list(userId);
        var rows = devices.stream()
                .map(d -> Map.of("id", d.id(), "name", d.name(), "platform", "desktop", "revoked", d.revoked()))
                .toList();
        ctx.json(200, Map.of("devices", rows));
    }

    public static void revoke(Ctx ctx) {
        String userId = ctx.attr("userId", String.class);
        String deviceId = ctx.param("id");
        Devices.revoke(userId, deviceId);
        RefreshTokens.revokeAllForDevice(deviceId);
        ctx.noContent();
    }
}