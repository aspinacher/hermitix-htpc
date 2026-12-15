package com.bb_docs.hermitix.server.api.event;

import java.time.Instant;

/** 平台事件根（sealed：事件集合封闭，新增事件须改 api 并升次版本）。 */
public sealed interface ServerEvent
        permits ServerEvent.UserLoggedIn, ServerEvent.PluginStarted, ServerEvent.PluginStopped,
        ServerEvent.ConfigChanged, ServerEvent.MediaUploaded, ServerEvent.PhotoDeleted,
        ServerEvent.GalleryDeleted, ServerEvent.TagDeleted, ServerEvent.AlbumDeleted,
        ServerEvent.AlbumPasswordChanged, ServerEvent.TrashCreated, ServerEvent.TrashPurgeSoon,
        ServerEvent.PurgeCompleted {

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

    /** 照片删除（vision-plugin 发布，audit 消费；破坏性操作可追溯）。 */
    record PhotoDeleted(String photoId, String actorUserId, Instant occurredAt) implements ServerEvent {
    }

    /** 图库删除（含级联；vision-plugin 发布，audit 消费）。 */
    record GalleryDeleted(String galleryId, String actorUserId, Instant occurredAt) implements ServerEvent {
    }

    /** 标签删除（vision-plugin 发布，audit 消费）。 */
    record TagDeleted(String tagId, String actorUserId, Instant occurredAt) implements ServerEvent {
    }

    /** 相册删除（vision-plugin 发布，audit 消费）。 */
    record AlbumDeleted(String albumId, String actorUserId, Instant occurredAt) implements ServerEvent {
    }

    /** 第238轮·§3 空间密码：设/改/取消相册口令（不含明文/散列——audit 只记动作与开关态）。 */
    record AlbumPasswordChanged(String albumId, String actorUserId, boolean passwordEnabled, Instant occurredAt) implements ServerEvent {
    }

    /** COM-05：软删入站时刻（G5 起点；vision/docs/storage 三回收站同构，domain 区分 vision|docs|storage）。 */
    record TrashCreated(String domain, String itemId, String ownerId, Instant purgeAfter, String actorUserId, Instant occurredAt) implements ServerEvent {
    }

    /** COM-05：T-1「明日清理」预警（G5「清理前 100% 通知」主路径；域侧清理调度器在到期前发射，ownerId=通知路由目标）。 */
    record TrashPurgeSoon(String domain, String itemId, String ownerId, Instant purgeAfter, Instant occurredAt) implements ServerEvent {
    }

    /** COM-05：清理完成（三域 purgeExpired/purgeAll/彻底删；actorUserId=通知路由目标——域侧已解析到可通知用户）。 */
    record PurgeCompleted(String domain, int purgedCount, java.util.List<String> itemIds, String actorUserId, Instant occurredAt) implements ServerEvent {
    }
}
