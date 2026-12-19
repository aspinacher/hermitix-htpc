package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.BodyReads;
import com.bb_docs.hermitix.server.api.http.PayloadTooLargeException;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.time.Instant;
import java.time.ZoneOffset;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.stream.Stream;

/**
 * 文件管理域（A 版：浏览+下载）专属浏览根服务——只读 list/download，无写端点（完整版上传/删/改/移后续批）。
 *
 * <p>浏览根=插件配置 {@code fs.root}（storage-plugin 命名空间）：相对路径按进程工作目录解析
 * （容器 WORKDIR=/app → /app/files；宿主部署按启动目录）；绝对路径直接使用。根必须指向专属目录——
 * 严禁配置到应用配置/系统目录（application.yml 含 jwt-secret 等敏感配置）。根不存在不报错：
 * list 返回空 entries + rootMissing 标记，前端空态引导（契约见 {@link FsListResult}）。
 *
 * <p>路径安全（红线，与 LocalStorageAccess#resolveObjectPath 同口径三层防护）：
 * <ol>
 *   <li>词法预检：控制字符 → 400；绝对路径/带根（含 UNC、Windows 盘符与冒号形态）→ 403；</li>
 *   <li>normalize 后 startsWith(root) 包含判定 → 逃逸 403（覆盖 ../../ 与编码还原后的 ../）；</li>
 *   <li>最近存在祖先 toRealPath 包含判定 → 符号链接逃逸 403。</li>
 * </ol>
 * 全部违规给可见错误码（R2 禁静默）：400 参数非法 / 403 逃逸 / 404 不存在 / 413 超限。
 */
public final class FsBrowseService {

    /** 列表条目：type=dir|file；size 目录为 null；mtime=ISO-8601 UTC。 */
    public record FsEntry(String name, String type, Long size, String mtime) {
    }

    /** list 结果：path=回显的规范化相对路径；root=浏览根绝对路径（admin-only 端点，供前端空态引导展示）。 */
    public record FsListResult(String path, String root, boolean rootMissing, boolean truncated, List<FsEntry> entries) {
    }

    /** download 前置解析结果：path=安全解析后的绝对路径；name=下载文件名。 */
    public record FsDownload(Path path, String name) {
    }

    /** 单目录列表上限（超出截断并给 truncated 标记，前端可见）；与 S3 list maxKeys 语义同源。 */
    static final int LIST_MAX_ENTRIES = 1000;

    private static final DateTimeFormatter MTIME = DateTimeFormatter.ISO_INSTANT;

    private final PluginContext ctx;
    private final Path forcedRoot;
    private final long maxDownloadBytes;

    public FsBrowseService(PluginContext ctx) {
        this(ctx, null, BodyReads.MAX_RAW_BYTES);
    }

    /** 测试缝：显式根与下载上限（生产构造恒走配置根 + BodyReads.MAX_RAW_BYTES）。 */
    FsBrowseService(PluginContext ctx, Path forcedRoot, long maxDownloadBytes) {
        this.ctx = ctx;
        this.forcedRoot = forcedRoot;
        this.maxDownloadBytes = maxDownloadBytes;
    }

    /**
     * 浏览根：配置 fs.root（缺省 "files"）；相对 → 进程工作目录解析；绝对 → 直接使用。
     * 每次调用重读配置（与 LocalStorageAccess「配置变更即按新根解析」同口径，防漂移）。
     */
    public Path rootPath() {
        if (forcedRoot != null) {
            return forcedRoot.toAbsolutePath().normalize();
        }
        String configured = ctx.config().get(ctx.pluginId(), "fs.root", "files");
        configured = configured == null ? "" : configured.trim();
        if (configured.isEmpty()) {
            configured = "files";
        }
        Path p;
        try {
            p = Paths.get(configured);
        } catch (RuntimeException invalid) {
            throw ApiException.validation("fs.root 配置非法: " + configured);
        }
        Path root = p.isAbsolute() ? p : Paths.get("").toAbsolutePath().resolve(p);
        return root.normalize();
    }

    /**
     * 相对路径 → 安全绝对路径（三层防护，见类注释）。rel 空/blank → 根本身。
     * 根不存在时 real 层跳过（无祖先可验）——由调用方先处理 rootMissing。
     */
    public Path resolve(String rel) {
        Path root = rootPath();
        String raw = rel == null ? "" : rel;
        for (int i = 0; i < raw.length(); i++) {
            char c = raw.charAt(i);
            if (c < 0x20 || c == 0x7F) {
                throw ApiException.badRequest("path 含控制字符: " + raw);
            }
        }
        if (raw.isBlank()) {
            return root;
        }
        Path candidate;
        try {
            candidate = Paths.get(raw);
        } catch (RuntimeException invalid) {
            throw ApiException.badRequest("path 非法: " + raw);
        }
        // 第一层（词法）：绝对/带根/盘符冒号形态一律拒绝（Windows UNC 与盘符相对形态 C:foo 均在此拦截）
        if (candidate.isAbsolute() || candidate.getRoot() != null || raw.indexOf(':') >= 0) {
            throw ApiException.forbidden("path 逃逸: 禁止绝对路径或盘符形态: " + raw);
        }
        // 第二层（normalize 包含）：.. 段解析后必须仍在根内
        Path target = root.resolve(candidate).normalize();
        if (!target.startsWith(root)) {
            throw ApiException.forbidden("path 逃逸根目录: " + raw);
        }
        // 第三层（real 包含）：最近存在祖先的 real 路径必须仍在根 real 路径内（符号链接逃逸）
        Path cur = target;
        while (cur != null && !Files.exists(cur, LinkOption.NOFOLLOW_LINKS)) {
            cur = cur.getParent();
        }
        if (cur != null && Files.exists(root, LinkOption.NOFOLLOW_LINKS)) {
            try {
                Path realRoot = root.toRealPath();
                Path realCur = cur.toRealPath();
                if (!realCur.startsWith(realRoot)) {
                    throw ApiException.forbidden("path 符号链接逃逸: " + raw);
                }
            } catch (IOException failure) {
                throw ApiException.internal("real 路径解析失败: " + failure.getMessage());
            }
        }
        return target;
    }

    /** 根相对路径回显（/ 分隔；根本身 → ""）。 */
    static String relativize(Path root, Path target) {
        java.nio.file.Path relative = root.relativize(target);
        if (relative.isAbsolute()) {
            return "";
        }
        String joined = String.join("/", java.util.Arrays.stream(relative.toString().split("[\\\\/]+"))
                .filter(s -> !s.isEmpty()).toList());
        return joined;
    }

    /**
     * 目录列表：根缺失 → 空 entries + rootMissing（不报错）；目标非目录 → 404；
     * 条目目录优先 + 名称不区分大小写排序；超 LIST_MAX_ENTRIES 截断 + truncated 标记。
     */
    public FsListResult list(String rel) {
        Path root = rootPath();
        if (!Files.exists(root, LinkOption.NOFOLLOW_LINKS) || !Files.isDirectory(root)) {
            return new FsListResult("", root.toString(), true, false, List.of());
        }
        Path target = resolve(rel);
        if (!Files.exists(target, LinkOption.NOFOLLOW_LINKS) || !Files.isDirectory(target)) {
            throw ApiException.notFound("目录不存在: " + (rel == null ? "" : rel));
        }
        List<FsEntry> all = new ArrayList<>();
        try (Stream<Path> walk = Files.list(target)) {
            walk.forEach(child -> {
                boolean dir = Files.isDirectory(child);
                long size = -1;
                Instant mtime = Instant.EPOCH;
                try {
                    var attrs = Files.readAttributes(child, java.nio.file.attribute.BasicFileAttributes.class);
                    size = attrs.size();
                    mtime = attrs.lastModifiedTime().toInstant();
                } catch (IOException failure) {
                    // 单个条目属性读取失败（竞态删除等）：跳过该条目，不让整表失败
                    return;
                }
                all.add(new FsEntry(child.getFileName().toString(), dir ? "dir" : "file",
                        dir ? null : size, MTIME.format(mtime.atOffset(ZoneOffset.UTC))));
            });
        } catch (IOException failure) {
            throw ApiException.internal("目录读取失败: " + failure.getMessage());
        }
        all.sort(Comparator.comparing((FsEntry en) -> !"dir".equals(en.type()))
                .thenComparing(FsEntry::name, String.CASE_INSENSITIVE_ORDER));
        boolean truncated = all.size() > LIST_MAX_ENTRIES;
        List<FsEntry> entries = truncated ? List.copyOf(all.subList(0, LIST_MAX_ENTRIES)) : List.copyOf(all);
        return new FsListResult(relativize(root, target), root.toString(), false, truncated, entries);
    }

    /**
     * 下载前置：相对路径必须解析为存在的常规文件（目录 → 400；缺失 → 404；根缺失 → 404）。
     * 尺寸预检超 maxDownloadBytes → 413（PayloadTooLargeException，宿主按 ErrorCode.status 落状态）。
     */
    public FsDownload download(String rel) {
        Path root = rootPath();
        if (!Files.exists(root, LinkOption.NOFOLLOW_LINKS) || !Files.isDirectory(root)) {
            throw ApiException.notFound("浏览根目录不存在: " + root);
        }
        Path target = resolve(rel);
        if (!Files.exists(target, LinkOption.NOFOLLOW_LINKS)) {
            throw ApiException.notFound("文件不存在: " + (rel == null ? "" : rel));
        }
        if (Files.isDirectory(target)) {
            throw ApiException.badRequest("path 是目录，不可下载: " + rel);
        }
        if (!Files.isRegularFile(target)) {
            throw ApiException.badRequest("path 不是常规文件: " + rel);
        }
        try {
            long size = Files.size(target);
            if (size > maxDownloadBytes) {
                throw new PayloadTooLargeException("文件超过大小上限（" + maxDownloadBytes + " 字节）: " + rel);
            }
        } catch (IOException failure) {
            throw ApiException.internal("文件大小预检失败: " + failure.getMessage());
        }
        return new FsDownload(target, target.getFileName().toString());
    }
}
