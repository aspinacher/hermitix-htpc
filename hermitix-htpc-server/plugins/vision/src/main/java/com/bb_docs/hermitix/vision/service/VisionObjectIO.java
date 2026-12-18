package com.bb_docs.hermitix.vision.service;

import java.io.InputStream;

/**
 * 第294轮·vision I/O 绑定路由批：对象存储窄缝（profile 感知 I/O 契约）。
 *
 * <p>相册存储绑定决定<b>新写入</b>目标（绑定=该 profile 的存储；未绑定=vision 全局默认）。
 * 两种实现经 {@link VisionStorage#ioFor(String)} 分发：
 * <ul>
 *   <li>全局默认（profileId 空）→ {@link VisionStorage} 自身（自建 awssdk S3 客户端，现行为不变）；</li>
 *   <li>绑定 profile → {@link ProfileVisionObjectIO}（storage-plugin SPI StorageAccess：
 *       S3 profile=该 profile 的 S3 客户端；LOCAL profile=本地 FS 闸口，键纪律同该客户端）。</li>
 * </ul>
 *
 * <p>已存照片不迁移：photos 行记录写入时有效位置（vision_photo.storage_profile_id，空=全局默认）；
 * 读取/删除/移动/回收按行内 profile 解析，相册改绑不影响旧照片（语义披露见批回报）。
 */
public interface VisionObjectIO {

    /** 写对象（覆盖幂等）。 */
    void put(String key, byte[] bytes, String contentType);

    /** 服务端读取对象内容；调用方负责关闭流。 */
    InputStream readContent(String key);

    /** 对象迁移（源→目标同存储内；幂等口径同实现方说明）。 */
    void move(String fromKey, String toKey);

    /** 删除单个对象（幂等）。 */
    void deleteObject(String key);

    /** 对外 URL（直链口径）：S3=presign 直链；LOCAL=本地读取端点 URL（admin 会话语义，披露 5）。 */
    String presignGetUrl(String key, long ttlSeconds);

    /** 降级口径：true=该实现当前不可用（全局存储构造失败）；绑定实现恒 false（可用性由解析期报错承载）。 */
    default boolean isDegraded() {
        return false;
    }
}
