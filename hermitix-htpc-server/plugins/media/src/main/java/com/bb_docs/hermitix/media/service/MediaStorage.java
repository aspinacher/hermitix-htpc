package com.bb_docs.hermitix.media.service;

import java.io.IOException;

/**
 * 端点层依赖的对象存储缝（实现：StorageService/S3 兼容）。
 *
 * <p>MediaEndpoints 只经此接口取预签名直链 / 大小 / Range 字节，测试可以内存替身驱动
 * stream 全部分支（200/206/416/HEAD、object_missing 404），不依赖真实 S3。
 * 预签名直链端点固定为 s3.public-endpoint（M-6，缺失回落 s3.endpoint）。
 */
public interface MediaStorage {

    String bucket();

    /** 服务端自用 endpoint（健康探针/日志） */
    String endpoint();

    /** 客户端可达 endpoint（预签名） */
    String publicEndpoint();

    /** 播放直链（默认 TTL） */
    String presignGet(String key);

    /** 播放直链（自定义 TTL 秒） */
    String presignGet(String key, long ttlSeconds);

    /** SE-9 打磨：删除前缀下全部对象（删媒体清理孤儿转码产物）；返回删除数 */
    int deletePrefix(String prefix);

    /** SE-9：服务端自用内网预签名直链（ffmpeg 转码输入走 s3.endpoint 容器内地址） */
    String presignGetInternal(String key, long ttlSeconds);

    /** EN/SE-7：上传直链（默认 TTL） */
    String presignPut(String key);

    /** EN/SE-7：上传直链（自定义 TTL 秒） */
    String presignPut(String key, long ttlSeconds);
    /** EN/SE-7 兜底：服务端中转上传（rustfs 预签名 PUT 受限时的可用路径）。 */
    void put(String key, byte[] content, String contentType);

    /** 对象大小；不存在返回 -1 */
    long size(String key);

    boolean exists(String key);

    java.util.List<software.amazon.awssdk.services.s3.model.S3Object> listKeys(String prefix, int limit);

    void delete(String key);

    void upload(String key, java.nio.file.Path file, long size);

    /**
     * 读取对象（可带 Range）。
     *
     * @param rangeHeader HTTP Range 头原文（bytes=start-end）；null 取全量
     * @return 响应字节（调用方自行关闭语义由实现保证；本方法读完即关）
     */
    byte[] readRange(String key, String rangeHeader) throws IOException;
}
