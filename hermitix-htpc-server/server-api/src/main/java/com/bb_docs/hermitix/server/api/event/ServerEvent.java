package com.bb_docs.hermitix.server.api.event;

import java.time.Instant;

/** 平台事件根（sealed：事件集合封闭，新增事件须改 api 并升次版本）。 */
public sealed interface ServerEvent
        permits ServerEvent.UserLoggedIn, ServerEvent.PluginStarted, ServerEvent.PluginStopped,
        ServerEvent.ConfigChanged, ServerEvent.MediaUploaded {

    Instant occurredAt();

    /** 事件 schema 版本（FP-C92：破坏性变更升版本，消费方按版本兼容处理）。 */
    default int schemaVersion() {
        return 1;
    }

    /** 用户登录（auth-plugin 发布，audit/media 等消费）。 */
    record UserLoggedIn(String userId, String deviceId, Instant occurredAt) implements ServerEvent {
    }

    record PluginStarted(String pluginId, String version, Instant occurredAt) implements ServerEvent {
    }

    record PluginStopped(String pluginId, Instant occurredAt) implements ServerEvent {
    }

    record ConfigChanged(String pluginId, String key, String oldValue, String newValue, Instant occurredAt) implements ServerEvent {
    }

    record MediaUploaded(String objectKey, long size, String userId, Instant occurredAt) implements ServerEvent {
    }
}
