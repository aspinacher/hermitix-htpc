package com.bb_docs.hermitix.server.api.storage;

/**
 * 对象存储访问闸口（第233轮）：业务插件不直接碰 awssdk，经本接口做
 * put / get / presign / delete / exists。实现由 storage-plugin 持有（按 profile 缓存 S3Client）。
 */
public interface StorageAccess extends AutoCloseable {

    String bucket();

    /** 预签名直链（客户端可达地址）；ttlSeconds 秒。 */
    String presignGet(String key, long ttlSeconds);

    String presignPut(String key, long ttlSeconds);

    void put(String key, byte[] content, String contentType);

    byte[] get(String key);

    boolean exists(String key);

    void delete(String key);

    String publicEndpoint();

    @Override
    void close();
}
