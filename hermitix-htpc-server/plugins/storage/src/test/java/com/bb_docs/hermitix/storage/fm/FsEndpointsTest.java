package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 2026-12-19 文件管理域批（A 版：浏览+下载）：/api/fs/** 端点+服务回环。
 *
 * <p>覆盖：list 根/子目录/根缺失标记/条目排序与字段；download 回环+Content-Disposition+尺寸上限 413；
 * 路径穿越安全红线全拒（../、..\、编码 %2e%2e%2f、绝对路径 /etc/passwd、Windows 盘符 C:\、盘符相对 C:foo、
 * 控制字符）+ 符号链接逃逸 403（平台不支持则 skip）；admin 守卫四态；配置根解析（绝对/相对/缺省）。
 */
class FsEndpointsTest {

    private static final ObjectMapper JSON = new ObjectMapper();

    @TempDir
    Path root;

    private FmTestContext ctx;
    private FmTestAuthService auth;
    private FsBrowseService service;
    private FmTestRouter router;

    @BeforeEach
    void setUp() throws Exception {
        auth = new FmTestAuthService();
        auth.withPrincipal(FmTestAuthService.admin("root"));
        ctx = new FmTestContext(auth);
        ctx.configOverrides.put("storage-plugin:fs.root", root.toString());
        service = new FsBrowseService(ctx);
        router = new FmTestRouter();
        FsEndpoints.register(router, ctx, service);
        // 固定夹具：docs/ 子目录 + 两个文件（大小写混合验证不区分大小写排序）
        Files.createDirectories(root.resolve("docs"));
        Files.writeString(root.resolve("docs").resolve("inner.md"), "inner");
        Files.writeString(root.resolve("Alpha.txt"), "hello-fs");
        Files.writeString(root.resolve("beta.log"), "x".repeat(300));
    }

    // ---------------------------------------------------------------- list

    @Test
    @DisplayName("list 根：目录优先+不区分大小写排序；字段齐全；path/root/rootMissing 契约")
    void listRootSorted() throws Exception {
        FmTestExchange exchange = new FmTestExchange("GET", "/api/fs/list", null, "", null);
        router.dispatch(exchange);
        assertEquals(200, exchange.captured().status());
        JsonNode data = JSON.readTree(exchange.captured().bodyText());
        assertEquals("", data.get("path").asText());
        assertFalse(data.get("rootMissing").asBoolean());
        assertFalse(data.get("truncated").asBoolean());
        JsonNode entries = data.get("entries");
        assertEquals(3, entries.size());
        // 目录优先：docs 第一；文件按不区分大小写名称序：Alpha.txt < beta.log
        assertEquals("docs", entries.get(0).get("name").asText());
        assertEquals("dir", entries.get(0).get("type").asText());
        assertTrue(entries.get(0).get("size").isNull(), "目录 size=null");
        assertEquals("Alpha.txt", entries.get(1).get("name").asText());
        assertEquals("file", entries.get(1).get("type").asText());
        assertEquals(8, entries.get(1).get("size").asLong());
        assertNotNull(entries.get(1).get("mtime").asText());
        assertEquals("beta.log", entries.get(2).get("name").asText());
        assertEquals(300, entries.get(2).get("size").asLong());
    }

    @Test
    @DisplayName("list 子目录导航：path 作用域+回显")
    void listSubdir() throws Exception {
        FmTestExchange exchange = new FmTestExchange("GET", "/api/fs/list", null, "path=docs", null);
        router.dispatch(exchange);
        JsonNode data = JSON.readTree(exchange.captured().bodyText());
        assertEquals("docs", data.get("path").asText());
        assertEquals(1, data.get("entries").size());
        assertEquals("inner.md", data.get("entries").get(0).get("name").asText());
    }

    @Test
    @DisplayName("list 不存在的目录 → 404 可见")
    void listMissingDir() {
        ApiException failure = assertThrows(ApiException.class, () -> service.list("no-such-dir"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code());
        assertTrue(failure.getMessage().contains("目录不存在"), failure.getMessage());
    }

    @Test
    @DisplayName("根缺失 → 空 entries + rootMissing 标记（不报错，前端空态引导契约）")
    void rootMissingMarked() {
        FsBrowseService missing = new FsBrowseService(ctx, root.resolve("not-created-yet"), 1024);
        FsBrowseService.FsListResult result = missing.list("");
        assertTrue(result.rootMissing());
        assertTrue(result.entries().isEmpty());
        assertEquals("", result.path());
        assertEquals(root.resolve("not-created-yet").toString(), result.root());
    }

    // ---------------------------------------------------------------- traversal defense (红线)

    @Test
    @DisplayName("穿越红线全拒：上跳 ../ 与反斜杠形态、编码 %2e%2e%2f、/etc/passwd、盘符与 UNC → 403；控制字符 → 400")
    void traversalRejected() throws Exception {
        Path outside = root.getParent().resolve("fs-outside-" + System.nanoTime());
        Files.createDirectories(outside);
        Files.writeString(outside.resolve("secret.txt"), "top-secret");
        String outName = outside.getFileName().toString();
        boolean windows = System.getProperty("os.name", "").toLowerCase().contains("win");
        // 跨平台必拒：正斜杠上跳 / 编码还原上跳 / POSIX 绝对路径（Windows 带根拦截）/ 盘符冒号形态
        List<String> forbiddenCross = List.of(
                "../" + outName + "/secret.txt",
                "docs/../../" + outName + "/secret.txt",
                "/etc/passwd",
                "C:foo");
        // Windows 形态：反斜杠上跳 / 双分隔盘符 / UNC——Windows 一律 403；POSIX 上反斜杠是合法文件名字符
        // （不构成逃逸，按不存在 404 可见拒绝，同样不泄露根外数据）
        String bs = "\\";
        List<String> forbiddenWinForms = List.of(
                ".." + bs + outName + bs + "secret.txt",
                "C:" + bs + bs + "Windows" + bs + bs + "win.ini",
                bs + bs + "server" + bs + "share" + bs + "file");
        for (String bad : forbiddenCross) {
            ApiException listFailure = assertThrows(ApiException.class, () -> service.list(bad), "list must reject: " + bad);
            assertEquals(ErrorCode.FORBIDDEN, listFailure.code(), "list 403: " + bad);
            ApiException dlFailure = assertThrows(ApiException.class, () -> service.download(bad), "download must reject: " + bad);
            assertEquals(ErrorCode.FORBIDDEN, dlFailure.code(), "download 403: " + bad);
        }
        for (String bad : forbiddenWinForms) {
            ApiException listFailure = assertThrows(ApiException.class, () -> service.list(bad), "list must reject: " + bad);
            if (windows) {
                assertEquals(ErrorCode.FORBIDDEN, listFailure.code(), "list 403 (win): " + bad);
            } else {
                assertTrue(listFailure.code() == ErrorCode.FORBIDDEN || listFailure.code() == ErrorCode.NOT_FOUND,
                        "visible rejection (posix): " + bad + " got " + listFailure.code());
            }
            ApiException dlFailure = assertThrows(ApiException.class, () -> service.download(bad), "download must reject: " + bad);
            if (windows) {
                assertEquals(ErrorCode.FORBIDDEN, dlFailure.code(), "download 403 (win): " + bad);
            } else {
                assertTrue(dlFailure.code() == ErrorCode.FORBIDDEN || dlFailure.code() == ErrorCode.NOT_FOUND,
                        "visible rejection (posix): " + bad);
            }
        }
        // 控制字符 → 400（参数非法，先于逃逸语义）
        ApiException ctl = assertThrows(ApiException.class, () -> service.list("bad\u0000path"));
        assertEquals(ErrorCode.BAD_REQUEST, ctl.code());
        // 端到端：URL 编码串走 query string → host 解码（%2e%2e%2f → ../）→ 403
        FmTestExchange exchange = new FmTestExchange("GET", "/api/fs/list", null,
                "path=%2e%2e%2f" + outName + "%2fsecret.txt", null);
        ApiException viaQuery = assertThrows(ApiException.class, () -> router.dispatch(exchange));
        assertEquals(ErrorCode.FORBIDDEN, viaQuery.code());
        Files.deleteIfExists(outside.resolve("secret.txt"));
        Files.deleteIfExists(outside);
    }

    @Test
    @DisplayName("符号链接逃逸：根内 symlink 指向根外 → list/download 均 403（平台不支持则 skip）")
    void symlinkEscapeForbidden() throws Exception {
        Path outside = Files.createTempDirectory("fs-symlink-outside");
        Files.writeString(outside.resolve("secret.txt"), "leak");
        Path linkedDir = root.resolve("linked");
        try {
            Files.createSymbolicLink(linkedDir, outside);
        } catch (Exception unsupported) {
            Assumptions.assumeTrue(false, "平台不支持符号链接，skip: " + unsupported.getMessage());
            return;
        }
        try {
            ApiException dirFailure = assertThrows(ApiException.class, () -> service.list("linked"));
            assertEquals(ErrorCode.FORBIDDEN, dirFailure.code(), dirFailure.getMessage());
            ApiException fileFailure = assertThrows(ApiException.class, () -> service.download("linked/secret.txt"));
            assertEquals(ErrorCode.FORBIDDEN, fileFailure.code(), fileFailure.getMessage());
            // 根内文件 symlink 指向根外：download 同拒
            Path linkFile = root.resolve("link.txt");
            Files.createSymbolicLink(linkFile, outside.resolve("secret.txt"));
            try {
                ApiException lf = assertThrows(ApiException.class, () -> service.download("link.txt"));
                assertEquals(ErrorCode.FORBIDDEN, lf.code());
            } finally {
                Files.deleteIfExists(linkFile);
            }
        } finally {
            Files.deleteIfExists(linkedDir);
            Files.deleteIfExists(outside.resolve("secret.txt"));
            Files.deleteIfExists(outside);
        }
    }

    // ---------------------------------------------------------------- download

    @Test
    @DisplayName("download 回环：200+字节一致+Content-Type+Content-Disposition attachment（RFC 5987 文件名）")
    void downloadHappy() throws Exception {
        FmTestExchange exchange = new FmTestExchange("GET", "/api/fs/download", null, "path=Alpha.txt", null);
        router.dispatch(exchange);
        FmTestExchange.Captured captured = exchange.captured();
        assertEquals(200, captured.status());
        assertEquals("hello-fs", new String(captured.bodyBytes(), StandardCharsets.UTF_8));
        assertEquals("text/plain; charset=utf-8", captured.contentType());
        Map<String, String> headers = captured.extraHeaders();
        assertNotNull(headers, "Content-Disposition 附加头必须下发");
        String cd = headers.get("Content-Disposition");
        assertTrue(cd.startsWith("attachment;"), cd);
        assertTrue(cd.contains("filename=\"Alpha.txt\""), cd);
        assertTrue(cd.contains("filename*=UTF-8''Alpha.txt"), cd);
        // 中文文件名：ASCII 回退下划线 + filename* 百分号编码
        Files.writeString(root.resolve("报告.txt"), "cn");
        FmTestExchange cn = new FmTestExchange("GET", "/api/fs/download", null, "path=" + java.net.URLEncoder.encode("报告.txt", StandardCharsets.UTF_8), null);
        router.dispatch(cn);
        String cdCn = cn.captured().extraHeaders().get("Content-Disposition");
        assertTrue(cdCn.contains("filename=\"__.txt\""), cdCn);
        assertTrue(cdCn.contains("filename*=UTF-8''"), cdCn);
    }

    @Test
    @DisplayName("download 错误面：缺文件 404 / 目录 400 / 缺参数 400 / 根缺失 404")
    void downloadErrorSurface() throws Exception {
        ApiException missing = assertThrows(ApiException.class, () -> service.download("nope.txt"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code());
        ApiException dir = assertThrows(ApiException.class, () -> service.download("docs"));
        assertEquals(ErrorCode.BAD_REQUEST, dir.code());
        assertTrue(dir.getMessage().contains("目录"), dir.getMessage());
        // 缺参数走端点层
        FmTestExchange noParam = new FmTestExchange("GET", "/api/fs/download", null, "", null);
        ApiException badParam = assertThrows(ApiException.class, () -> router.dispatch(noParam));
        assertEquals(ErrorCode.BAD_REQUEST, badParam.code());
        // 根缺失
        FsBrowseService missingRoot = new FsBrowseService(ctx, root.resolve("gone"), 1024);
        ApiException rootGone = assertThrows(ApiException.class, () -> missingRoot.download("a.txt"));
        assertEquals(ErrorCode.NOT_FOUND, rootGone.code());
        assertTrue(rootGone.getMessage().contains("浏览根目录不存在"), rootGone.getMessage());
    }

    @Test
    @DisplayName("download 尺寸上限：超限 413（PayloadTooLarge → ErrorCode.PAYLOAD_TOO_LARGE）")
    void downloadSizeCap() throws Exception {
        FsBrowseService smallCap = new FsBrowseService(ctx, root, 8);
        Path big = root.resolve("big.bin");
        Files.write(big, "x".repeat(20).getBytes(StandardCharsets.UTF_8));
        ApiException tooLarge = assertThrows(ApiException.class, () -> smallCap.download("big.bin"));
        assertEquals(ErrorCode.PAYLOAD_TOO_LARGE, tooLarge.code());
        assertEquals(413, tooLarge.httpStatus());
        // 上限内正常
        FsBrowseService.FsDownload ok = smallCap.download("docs/inner.md");
        assertEquals("inner.md", ok.name());
    }

    // ---------------------------------------------------------------- permission + config root

    @Test
    @DisplayName("admin 守卫四态：admin 通过 / 非 admin 403 / 无 principal 403 / 坏 token 401（两条路由同口径）")
    void guardSurface() throws Exception {
        for (String path : List.of("/api/fs/list", "/api/fs/download")) {
            boolean[] reached = {false};
            FmTestExchange exchange = new FmTestExchange("GET", path, null, null, null);
            FmEndpoints.adminGuard(ctx).handle(exchange, chain -> reached[0] = true);
            assertTrue(reached[0], "admin must reach: " + path);

            auth.withPrincipal(FmTestAuthService.user("kid"));
            ApiException forbidden = assertThrows(ApiException.class,
                    () -> FmEndpoints.adminGuard(ctx).handle(new FmTestExchange("GET", path, null, null, null), chain -> { }));
            assertEquals(403, forbidden.httpStatus());

            auth.withPrincipal(null);
            ApiException noPrincipal = assertThrows(ApiException.class,
                    () -> FmEndpoints.adminGuard(ctx).handle(new FmTestExchange("GET", path, null, null, null), chain -> { }));
            assertEquals(403, noPrincipal.httpStatus());

            auth.withGuard(FmTestAuthService.Guard.UNAUTHORIZED);
            ApiException unauthorized = assertThrows(ApiException.class,
                    () -> FmEndpoints.adminGuard(ctx).handle(new FmTestExchange("GET", path, null, null, null), chain -> { }));
            assertEquals(ErrorCode.UNAUTHORIZED, unauthorized.code());
            // 复位
            auth.withGuard(FmTestAuthService.Guard.PASS);
            auth.withPrincipal(FmTestAuthService.admin("root"));
        }
    }

    @Test
    @DisplayName("配置根解析：绝对路径直用 / 相对路径按工作目录 / 缺省 files / 路由注册两条 GET")
    void configRootResolution() throws Exception {
        assertEquals(root.toAbsolutePath().normalize(), service.rootPath());
        // 相对形态：解析到工作目录下（不要求存在）
        FmTestContext relCtx = new FmTestContext(auth);
        relCtx.configOverrides.put("storage-plugin:fs.root", "fm-rel-probe-root");
        Path relRoot = new FsBrowseService(relCtx).rootPath();
        assertTrue(relRoot.isAbsolute(), "相对配置必须解析为绝对路径");
        assertTrue(relRoot.endsWith(Path.of("fm-rel-probe-root")), relRoot.toString());
        // 缺省=files（工作目录下）
        FmTestContext defCtx = new FmTestContext(auth);
        Path defRoot = new FsBrowseService(defCtx).rootPath();
        assertTrue(defRoot.endsWith(Path.of("files")), defRoot.toString());
        // 路由注册：恰好两条 GET（/api/fs/list、/api/fs/download）
        assertEquals(2, router.routeCount());
    }
}
