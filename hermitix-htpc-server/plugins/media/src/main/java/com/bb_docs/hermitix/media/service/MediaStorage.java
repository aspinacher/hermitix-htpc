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
