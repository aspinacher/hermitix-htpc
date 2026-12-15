package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** devices 行（A7/A9 设备注册；cached_cores 为 JSON 数组字符串 [{templateId,version}]）。 */
public record DeviceRow(
        String id,
        long userId,
        String name,
        String os,
        String arch,
        String cachedCores,
        Instant lastSeenAt,
        Instant createdAt) {
}
