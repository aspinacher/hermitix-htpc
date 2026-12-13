package com.bb_docs.hermitix.server.api.spi;

import java.util.Optional;

/**
 * 存储配置查询 SPI（第233轮）：业务插件（vision/media/...）经 ctx.service(StorageProfiles.class)
 * 解析「空间用哪个对象存储」。实现由 storage-plugin 提供（admin CRUD 在它自己的端点里）。
 * 只读查询 + 客户端获取；不含密钥输出。
 */
public interface StorageProfiles {

    /** 按 id 取配置（不存在返回 empty）。 */
    Optional<com.bb_docs.hermitix.server.api.storage.StorageProfileView> find(String id);

    /** 解析域级优先、全局兜底；都没有返回 empty。 */
    Optional<com.bb_docs.hermitix.server.api.storage.StorageProfileView> resolve(String pluginId);

    /** 供上传/读取用的 S3 操作（内部按 profile 缓存客户端）；profileId 为空时用 resolve(pluginId)。 */
    com.bb_docs.hermitix.server.api.storage.StorageAccess access(String pluginId, String profileId);
}
