package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.http.ApiException;

import java.nio.file.Path;
import java.nio.file.Paths;

/**
 * 第292轮：LOCAL 后端对象键白名单校验（单一事实源）。
 * 写路径（{@link LocalStorageAccess} put/get/delete/exists/list）与读端点
 * （{@link LocalObjectEndpoints}）共用同一口径，防「写禁读许」缝隙。
 *
 * <p>拒绝：空键、反斜杠、开头斜杠（绝对路径）、任何 {@code ..} 段、控制字符、
 * 超长（&gt;1024，对齐 S3 对象键上限）、Windows 盘符式绝对路径（Paths.isAbsolute）、
 * 保留前缀 {@code .storage-meta/}（校验哈希 sidecar 内部命名空间）。
 */
final class LocalObjectKeys {

    /** 对象键长度上限：对齐 S3 对象键 1024 字节规格。 */
    static final int MAX_KEY_LENGTH = 1024;

    /** sidecar（校验哈希）保留前缀首段；对象键禁用，防与内部元数据互踩。 */
    static final String META_PREFIX = ".storage-meta";

    private LocalObjectKeys() {
    }

    /** 校验并返回原键；非法抛 {@link ApiException#validation}（422）。 */
    static String requireValid(String key) {
        if (key == null || key.isBlank()) {
            throw ApiException.validation("对象键不能为空");
        }
        if (key.length() > MAX_KEY_LENGTH) {
            throw ApiException.validation("对象键过长（上限 " + MAX_KEY_LENGTH + " 字符）");
        }
        if (key.contains("\\")) {
            throw ApiException.validation("对象键不能含反斜杠: " + key);
        }
        if (key.startsWith("/")) {
            throw ApiException.validation("对象键不能以 / 开头: " + key);
        }
        for (String seg : key.split("/", -1)) {
            if ("..".equals(seg)) {
                throw ApiException.validation("对象键禁止路径穿越（..）: " + key);
            }
        }
        if (key.startsWith(META_PREFIX + "/") || META_PREFIX.equals(key)) {
            throw ApiException.validation("对象键禁用保留前缀 " + META_PREFIX + "/: " + key);
        }
        for (int i = 0; i < key.length(); i++) {
            if (Character.isISOControl(key.charAt(i))) {
                throw ApiException.validation("对象键不能含控制字符: " + key);
            }
        }
        Path path;
        try {
            path = Paths.get(key);
        } catch (RuntimeException invalid) {
            throw ApiException.validation("对象键非法: " + key);
        }
        if (path.isAbsolute()) {
            throw ApiException.validation("对象键不能是绝对路径: " + key);
        }
        return key;
    }

    /**
     * list 前缀校验：空=全量（合法）；非空按对象键同口径，但允许以 / 结尾（目录前缀）。
     */
    static String requireValidPrefix(String prefix) {
        if (prefix == null || prefix.isEmpty()) {
            return "";
        }
        String stripped = prefix.endsWith("/") ? prefix.substring(0, prefix.length() - 1) : prefix;
        if (stripped.isEmpty()) {
            return "";
        }
        return requireValid(stripped);
    }
}