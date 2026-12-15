package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.MediaStorage;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 内存 MediaStorage 替身（不连 S3/RustFS）：字幕内容存取、存在性、删除全走内存 map。
 * presign* 返回可识别的假 URL（测试只断言调用形状，不校验签名）。
 */
final class InMemoryMediaStorage implements MediaStorage {

    private final Map<String, byte[]> objects = new ConcurrentHashMap<>();
    private final Map<String, String> contentTypes = new LinkedHashMap<>();

    @Override
    public String bucket() {
        return "test-bucket";
    }

    @Override
    public String endpoint() {
        return "http://localhost:9000";
    }

    @Override
    public String publicEndpoint() {
        return endpoint();
    }

    @Override
    public String presignGet(String key) {
        return endpoint() + "/test-bucket/" + key;
    }

    @Override
    public String presignGet(String key, long ttlSeconds) {
        return presignGet(key);
    }

    @Override
    public String presignGetInternal(String key, long ttlSeconds) {
        return presignGet(key);
    }

    @Override
    public String presignPut(String key) {
        return presignGet(key);
    }

    @Override
    public String presignPut(String key, long ttlSeconds) {
        return presignGet(key);
    }

    @Override
    public void put(String key, byte[] content, String contentType) {
        objects.put(key, content);
        contentTypes.put(key, contentType);
    }

    @Override
    public long size(String key) {
        byte[] bytes = objects.get(key);
        return bytes == null ? -1 : bytes.length;
    }

    @Override
    public boolean exists(String key) {
        return objects.containsKey(key);
    }

    @Override
    public List<S3Object> listKeys(String prefix, int limit) {
        List<S3Object> out = new ArrayList<>();
        for (String key : objects.keySet()) {
            if (key.startsWith(prefix)) {
                out.add(S3Object.builder().key(key).size((long) objects.get(key).length).build());
            }
        }
        return out;
    }

    @Override
    public void delete(String key) {
        objects.remove(key);
        contentTypes.remove(key);
    }

    @Override
    public int deletePrefix(String prefix) {
        List<String> doomed = objects.keySet().stream().filter(key -> key.startsWith(prefix)).toList();
        doomed.forEach(this::delete);
        return doomed.size();
    }

    @Override
    public void upload(String key, Path file, long size) {
        throw new UnsupportedOperationException("测试替身不支持文件上传");
    }

    @Override
    public byte[] readRange(String key, String rangeHeader) throws IOException {
        byte[] bytes = objects.get(key);
        if (bytes == null) {
            throw new IOException("对象不存在: " + key);
        }
        return bytes.clone();
    }

    // ---------------------------------------------------------------- 测试断言助手

    void seed(String key, byte[] bytes) {
        objects.put(key, bytes);
    }

    byte[] get(String key) {
        return objects.get(key);
    }

    String contentTypeOf(String key) {
        return contentTypes.get(key);
    }
}