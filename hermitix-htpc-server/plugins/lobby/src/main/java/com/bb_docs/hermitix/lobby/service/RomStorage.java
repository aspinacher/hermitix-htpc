package com.bb_docs.hermitix.lobby.service;

/**
 * ROM 对象存储抽象（契约六节 B10/B11/B12）。
 * <p>生产实现=LobbyRomStorage（S3，照 BookStorage 模式）；单测用接口桩。
 * <p>接口不暴露 awssdk 类型：presign 直接返回客户端可达 URL 字符串。
 */
public interface RomStorage extends AutoCloseable {

    /** 存储不可用（降级模式）：写操作应报错。 */
    boolean isDegraded();

    void put(String key, byte[] content, String contentType);

    /** 预签名下载直链（public endpoint，客户端可达）；ttlSeconds 秒。 */
    String presignGetUrl(String key, long ttlSeconds);

    boolean exists(String key);

    void delete(String key);

    @Override
    void close();
}
