package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.storage.StorageAccess;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HexFormat;
import java.util.List;
import java.util.stream.Stream;

/**
 * 第292轮：LOCAL 后端对象访问闸口——{@link StorageAccess} 的本地文件系统实现
 * （与 S3 实现同 SPI 面：put/get/exists/delete；另备 list 供需要枚举的消费方）。
 *
 * <p>键=相对 local_path 根的对象键（写 local_path/&lt;key&gt;）；键白名单见 {@link LocalObjectKeys}，
 * 目录解析与符号链接逃逸防护见 {@link #resolveObjectPath}。写入后读回校验（尺寸+SHA-256），
 * 校验哈希存 sidecar（local_path/.storage-meta/&lt;key&gt;.sha256，list 不返回该前缀）。
 *
 * <p>与 S3 实现的语义差异（披露口径）：
 * <ul>
 *   <li>{@link #bucket()} 返回 null（LOCAL 无桶概念；StorageProfileView.bucket 同为 null）；</li>
 *   <li>{@link #get(String)} 对象不存在抛 404（S3 实现为 IllegalStateException——本端点是
 *       本地对象读取主消费方，404 语义与 presign 消费方兼容）；</li>
 *   <li>{@link #presignGet(String, long)} 返回本地读取端点 URL（无签名、TTL 不适用——本地端点
 *       走既有认证中间件口径，见 {@link LocalObjectEndpoints}）；</li>
 *   <li>{@link #presignPut(String, long)} 不支持（本批无写服务端点），抛 422 明示；</li>
 *   <li>{@link #publicEndpoint()} 返回本地端点基址（storage.public-base-url 配置）。</li>
 * </ul>
 */
final class LocalStorageAccess implements StorageAccess {

    /** list 返回条目：键=根相对路径（/ 分隔，含前缀）；size/lastModified 对齐 S3 list 语义。 */
    record LocalObject(String key, long size, Instant lastModified) {
    }

    private static final int LIST_WALK_LIMIT = 64;

    private final StorageProfile p;
    private final Path root;
    private final String publicBaseUrl;

    LocalStorageAccess(StorageProfile p, String publicBaseUrl, String localRoot) {
        this.p = p;
        this.publicBaseUrl = publicBaseUrl == null || publicBaseUrl.isBlank()
                ? "http://localhost:8080" : trimTrailingSlash(publicBaseUrl.trim());
        // local_path 校验/创建在保存期已完成（LocalPaths.requireRoot）；访问期按同一配置再解析一次
        // （相对路径的受控根=storage.local-root；配置变更即按新根解析——防漂移与防越权同源）。
        this.root = LocalPaths.requireRoot(p, localRoot);
    }

    /** 根目录（绝对规范化；已存在）。 */
    Path rootPath() {
        return root;
    }

    /**
     * 对象键 → 本地路径（词法白名单 + 词法包含 + 最近存在祖先 real 路径包含，三层防护）。
     * 逃逸抛 403；键非法抛 422。
     */
    Path resolveObjectPath(String key) {
        String k = LocalObjectKeys.requireValid(key);
        Path target = root.resolve(k).normalize();
        if (!target.startsWith(root)) {
            throw ApiException.forbidden("对象键逃逸根目录: " + key);
        }
        Path cur = target;
        while (cur != null && !Files.exists(cur, LinkOption.NOFOLLOW_LINKS)) {
            cur = cur.getParent();
        }
        if (cur != null) {
            try {
                Path realRoot = root.toRealPath();
                Path realCur = cur.toRealPath();
                if (!realCur.startsWith(realRoot)) {
                    throw ApiException.forbidden("对象键符号链接逃逸: " + key);
                }
            } catch (IOException failure) {
                throw ApiException.internal("real 路径解析失败: " + failure.getMessage());
            }
        }
        return target;
    }

    @Override
    public String bucket() {
        return null;
    }

    @Override
    public String publicEndpoint() {
        return publicBaseUrl;
    }

    @Override
    public String presignGet(String key, long ttlSeconds) {
        // 本地端点无签名语义：返回读取端点 URL（认证走既有中间件口径；TTL 不适用，忽略）。
        LocalObjectKeys.requireValid(key);
        String encodedKey = java.net.URLEncoder.encode(key, java.nio.charset.StandardCharsets.UTF_8);
        String encodedProfile = java.net.URLEncoder.encode(p.getId(), java.nio.charset.StandardCharsets.UTF_8);
        return publicBaseUrl + "/api/storage/local/object?profileId=" + encodedProfile + "&key=" + encodedKey;
    }

    @Override
    public String presignPut(String key, long ttlSeconds) {
        throw ApiException.validation("LOCAL 类型不支持预签名直传（本批无写服务端点）；请经服务端 put() 或域上传通道写入 key=" + key);
    }

    @Override
    public void put(String key, byte[] content, String contentType) {
        Path target = resolveObjectPath(key);
        byte[] data = content == null ? new byte[0] : content;
        try {
            Path parent = target.getParent();
            if (parent != null) {
                Files.createDirectories(parent);
            }
            Files.write(target, data);
            String hash = sha256Hex(data);
            Path meta = metaPath(key);
            Files.createDirectories(meta.getParent());
            Files.writeString(meta, hash);
            // 读回校验（尺寸+哈希）：写后立读，损坏即失败（规格「读回校验哈希或尺寸」）。
            byte[] back = Files.readAllBytes(target);
            if (back.length != data.length || !sha256Hex(back).equals(hash)) {
                throw new IOException("读回校验失败（尺寸或哈希不一致）key=" + key);
            }
        } catch (IOException failure) {
            throw ApiException.internal("本地写入失败 key=" + key + ": " + failure.getMessage());
        }
    }

    @Override
    public byte[] get(String key) {
        Path target = resolveObjectPath(key);
        if (!Files.isRegularFile(target)) {
            throw ApiException.notFound("对象不存在: " + key);
        }
        try {
            byte[] data = Files.readAllBytes(target);
            Path meta = metaPath(key);
            if (Files.isRegularFile(meta)) {
                String expected = Files.readString(meta).trim();
                if (!sha256Hex(data).equals(expected)) {
                    throw ApiException.internal("对象校验失败（哈希不一致，文件可能被外部改动）key=" + key);
                }
            }
            return data;
        } catch (IOException failure) {
            throw ApiException.internal("本地读取失败 key=" + key + ": " + failure.getMessage());
        }
    }

    @Override
    public boolean exists(String key) {
        return Files.isRegularFile(resolveObjectPath(key));
    }

    @Override
    public void delete(String key) {
        Path target = resolveObjectPath(key);
        try {
            Files.deleteIfExists(target);
            Files.deleteIfExists(metaPath(key));
        } catch (IOException failure) {
            throw ApiException.internal("本地删除失败 key=" + key + ": " + failure.getMessage());
        }
    }

    /**
     * 枚举对象键（S3 listObjectsV2 语义的本地等价：prefix 过滤、按键字典序、上限截断）。
     * sidecar 前缀 .storage-meta/ 不返回；目录不作为条目。
     */
    List<LocalObject> list(String prefix, int maxKeys) {
        String normalizedPrefix = LocalObjectKeys.requireValidPrefix(prefix);
        Path base = normalizedPrefix.isEmpty() ? root : resolveObjectPath(normalizedPrefix);
        if (!Files.isDirectory(base)) {
            return List.of();
        }
        int limit = Math.max(1, maxKeys);
        List<LocalObject> out = new ArrayList<>();
        try (Stream<Path> walk = Files.walk(base, LIST_WALK_LIMIT)) {
            List<Path> files = walk.filter(Files::isRegularFile).sorted().toList();
            for (Path file : files) {
                if (out.size() >= limit) {
                    break;
                }
                String key = relativizeKey(file);
                if (key == null || key.startsWith(LocalObjectKeys.META_PREFIX + "/")) {
                    continue;
                }
                if (!normalizedPrefix.isEmpty() && !key.startsWith(normalizedPrefix)) {
                    continue;
                }
                var attrs = Files.readAttributes(file, java.nio.file.attribute.BasicFileAttributes.class);
                out.add(new LocalObject(key, attrs.size(), attrs.lastModifiedTime().toInstant()));
            }
        } catch (IOException failure) {
            throw ApiException.internal("本地枚举失败 prefix=" + prefix + ": " + failure.getMessage());
        }
        out.sort(Comparator.comparing(LocalObject::key));
        return out;
    }

    @Override
    public void close() {
        // 无客户端资源（文件系统按需开关）
    }

    private Path metaDir() {
        return root.resolve(LocalObjectKeys.META_PREFIX);
    }

    private Path metaPath(String key) {
        return metaDir().resolve(key + ".sha256");
    }

    /** 文件 → 根相对键（/ 分隔，含前缀；S3 listObjectsV2 语义）；不在 root 下返回 null（防御）。 */
    private String relativizeKey(Path file) {
        Path relative = root.relativize(file);
        if (relative.isAbsolute()) {
            return null;
        }
        String joined = String.join("/", java.util.Arrays.stream(relative.toString().split("[\\\\/]+"))
                .filter(s -> !s.isEmpty()).toList());
        return joined.isEmpty() ? null : joined;
    }

    private static String sha256Hex(byte[] data) {
        try {
            return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(data));
        } catch (NoSuchAlgorithmException impossible) {
            throw new IllegalStateException("SHA-256 不可用", impossible);
        }
    }

    private static String trimTrailingSlash(String url) {
        return url.endsWith("/") ? url.substring(0, url.length() - 1) : url;
    }
}