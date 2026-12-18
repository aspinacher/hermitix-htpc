package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.http.ApiException;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;

/**
 * 第292轮：LOCAL 后端目录解析（防穿越单一事实源·保存校验与访问期共用）。
 *
 * <p>local_path 规则（用户裁决「服务器本地磁盘目录绑定」）：
 * <ul>
 *   <li>非空；≤512 字符（列宽）；段级 {@code ..} 预检拒绝（Windows 绝对路径的反斜杠是合法分隔符，不禁；
 *       穿越防线=.. 检查 + normalize + 受控根 contains + real 路径包含）；</li>
 *   <li>绝对路径：normalize 后直接使用（管理员显式绑定；根为符号链接时跟随——披露见批回报）；</li>
 *   <li>相对路径：必须落在受控根 storage.local-root（插件配置）内——resolve+normalize 后
 *       startsWith 白名单根，否则拒绝；</li>
 *   <li>目录不存在则创建（绑定即生效）；</li>
 *   <li>符号链接逃逸：相对形态下 local_path 的 real 路径必须仍在受控根 real 路径内</li>
 *   <li>对象键解析（{@link LocalStorageAccess#resolveObjectPath}）：词法 contains 检查 +
 *       最近存在祖先 toRealPath 包含检查（双层）。</li>
 * </ul>
 */
final class LocalPaths {

    /** local_path 列宽上限（VARCHAR(512)）。 */
    static final int MAX_LOCAL_PATH_LENGTH = 512;

    private LocalPaths() {
    }

    /**
     * 解析并校验 profile.local_path，返回绝对规范化路径（目录已确保存在）。
     *
     * @param profile        待校验配置（local_path 必填由调用方先检）
     * @param configuredRoot storage.local-root 配置值（相对路径的受控白名单根；可空=禁相对）
     */
    static Path requireRoot(StorageProfile profile, String configuredRoot) {
        String raw = profile.getLocalPath();
        if (raw == null || raw.isBlank()) {
            throw ApiException.validation("local_path 必填（type=LOCAL）");
        }
        String trimmed = raw.trim();
        if (trimmed.length() > MAX_LOCAL_PATH_LENGTH) {
            throw ApiException.validation("local_path 过长（上限 " + MAX_LOCAL_PATH_LENGTH + " 字符）");
        }
        Path candidate;
        try {
            candidate = Paths.get(trimmed);
        } catch (RuntimeException invalid) {
            throw ApiException.validation("local_path 非法: " + trimmed);
        }
        for (Path seg : candidate) {
            if ("..".equals(seg.toString())) {
                throw ApiException.validation("local_path 禁止路径穿越（..）: " + trimmed);
            }
        }
        Path base = null;
        Path root;
        if (candidate.isAbsolute()) {
            root = candidate.normalize();
        } else {
            String rootRaw = configuredRoot == null ? "" : configuredRoot.trim();
            if (rootRaw.isEmpty()) {
                throw ApiException.validation("相对 local_path 需配置 storage.local-root 受控根: " + trimmed);
            }
            base = Paths.get(rootRaw).toAbsolutePath().normalize();
            root = base.resolve(candidate).normalize();
            if (!root.startsWith(base)) {
                throw ApiException.validation("local_path 逃逸受控根 storage.local-root: " + trimmed);
            }
        }
        try {
            Files.createDirectories(root);
        } catch (IOException failure) {
            throw ApiException.validation("local_path 目录无法创建: " + trimmed + "（" + failure.getMessage() + "）");
        }
        if (base != null) {
            // 相对形态：符号链接逃逸预检——local_path real 路径必须仍在受控根 real 路径内
            try {
                Path baseReal = base.toRealPath();
                Path rootReal = root.toRealPath();
                if (!rootReal.startsWith(baseReal)) {
                    throw ApiException.validation("local_path 符号链接逃逸受控根: " + trimmed);
                }
            } catch (IOException failure) {
                throw ApiException.validation("local_path real 路径解析失败: " + failure.getMessage());
            }
        }
        return root;
    }
}