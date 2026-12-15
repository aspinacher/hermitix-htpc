package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.model.DocItem;
import com.bb_docs.hermitix.docs.service.DocsConfig;
import com.bb_docs.hermitix.docs.service.DocsStorage;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;
/**
 * SEC docs 收口批：既有端点族属主隔离（真实 H2 + 端点 handler，形态对齐 BookOwnershipTest）。
 * 缺口1：GET /api/docs 检索按请求者作用域（searchVisible/searchFulltextVisible）；
 * 缺口2：GET /api/docs/{id} 详情、/preview、/content 非属主=404（requireActiveDoc→findByIdVisible）；
 * 缺口3：GET/PUT /api/docs/block/{id} 非属主=404（requireBlockDoc→findByIdVisible）；
 * 域内审计新缺口：PUT/DELETE /api/docs/tags/tree/{id} 非属主=404（对齐 ownedTag 口径）。
 * 口径：非属主=不可见=不存在=404（docs 契约表无 403）；属主路径全量正例回归=单用户零行为变化。
 * 注：searchFulltextVisible 为 MySQL 专属（H2 无 MATCH...AGAINST 语法）——本测试面覆盖同构
 * WHERE 的 searchVisible；fulltext 路径的属主支由 XML 结构对等保证（待 MySQL 环境验证项已登记回报）。
 */
class DocsOwnershipTest {

    private DocsH2DataAccess data;
    private DocsTestRouter router;
    private String mdId;             // u1 的 md 文档
    private String pdfId;            // u1 的 pdf 文档
    private String foreignMdId;      // u2 的 md 文档
    private String blockId;          // u1 的块文档
    private String foreignBlockId;   // u2 的块文档
    private String u1TagId;          // u1 的标签
    private String u2TagId;          // u2 的标签

    record Inv(int httpStatus, com.bb_docs.hermitix.server.api.http.ErrorCode code, Object body) {
    }

    @BeforeEach
    void setUp() {
        data = DocsH2DataAccess.start();
        data.migrate(List.of(DocsH2DataAccess.MIGRATION_LOCATION), DocsH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.docs.mapper.DocsMappers.all());
        router = new DocsTestRouter();
        // 真实 DocsStorage：presign 本地签名照常（preview 属主路径可测）；bucket 探测失败仅告警（对齐 BookOwnershipTest）。
        DocsEndpoints.register(router, new DocsEndpoints.Ctx(data, DocsConfig.empty(),
                new DocsStorage(DocsConfig.empty()), new DocsTestAuthService(), false, null, null));
        mdId = seedDoc("u1", "网络配置手册", "md", "# 网络\nWiFi 密码说明");
        pdfId = seedDoc("u1", "贷款合同", "pdf", null);
        foreignMdId = seedDoc("u2", "沙丘笔记", "md", "arrakis 沙漠行星");
        blockId = seedBlockDoc("u1", "服务器架设手册");
        foreignBlockId = seedBlockDoc("u2", "别人的手册");
        u1TagId = seedTag("u1", "网络");
        u2TagId = seedTag("u2", "生活");
    }

    // ---------- 缺口1：检索作用域 ----------

    @Test
    @DisplayName("缺口1：GET /api/docs 列表/检索按请求者限定——u2 不含 u1 条目、检索不命中")
    void searchScopedToRequester() throws Exception {
        Inv u1 = invoke("GET", "/api/docs", null, Map.of(), null, "u1");
        assertEquals(200, u1.httpStatus());
        List<DocItem> u1Items = items(u1);
        assertEquals(2, u1Items.size(), "u1 列表只含自己两条");
        assertTrue(u1Items.stream().allMatch(d -> "u1".equals(d.getUserId())), "列表不得含他人条目");

        Inv u2All = invoke("GET", "/api/docs", null, Map.of(), null, "u2");
        assertEquals(200, u2All.httpStatus());
        assertEquals(1, items(u2All).size(), "u2 列表只含自己一条");
        assertEquals(foreignMdId, items(u2All).get(0).getId());

        // u2 检索 u1 的标题/内容：不可见=不命中
        Inv u2ForeignTitle = invoke("GET", "/api/docs", "q=" + enc("网络配置手册"), Map.of(), null, "u2");
        assertEquals(200, u2ForeignTitle.httpStatus());
        assertTrue(items(u2ForeignTitle).isEmpty(), "u2 检索 u1 标题=空");
        Inv u2ForeignContent = invoke("GET", "/api/docs", "q=" + enc("WiFi"), Map.of(), null, "u2");
        assertTrue(items(u2ForeignContent).isEmpty(), "u2 检索 u1 正文=空");

        // u1 检索自己的标题照常命中（单用户零变化）
        Inv u1Own = invoke("GET", "/api/docs", "q=" + enc("WiFi"), Map.of(), null, "u1");
        assertEquals(1, items(u1Own).size(), "u1 检索自己正文照常命中");
    }

    // ---------- 缺口2：详情/preview/content 属主口径 ----------

    @Test
    @DisplayName("缺口2：GET /api/docs/{id} 详情——u2 读 u1 文档=404；u1 读自己=200")
    void docDetailScopedToRequester() throws Exception {
        Inv foreign = invoke("GET", "/api/docs/{id}", null, Map.of("id", mdId), null, "u2");
        assertEquals(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, foreign.code(), "u2 读 u1 文档详情=404");
        assertEquals(404, foreign.httpStatus());

        Inv own = invoke("GET", "/api/docs/{id}", null, Map.of("id", mdId), null, "u1");
        assertEquals(200, own.httpStatus(), "u1 读自己文档详情不受影响");

        Inv missing = invoke("GET", "/api/docs/{id}", null, Map.of("id", "no-such-id"), null, "u1");
        assertEquals(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, missing.code(), "不存在 id 仍 404");
    }

    @Test
    @DisplayName("缺口2：GET /api/docs/{id}/preview——u2 不得取得 u1 文档预签名直链；u1 直链照常")
    void previewScopedToRequester() throws Exception {
        Inv foreign = invoke("GET", "/api/docs/{id}/preview", null, Map.of("id", pdfId), null, "u2");
        assertEquals(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, foreign.code(), "u2 不得对 u1 文档取得直链");

        Inv own = invoke("GET", "/api/docs/{id}/preview", null, Map.of("id", pdfId), null, "u1");
        assertEquals(200, own.httpStatus(), "u1 预览不受影响");
        Map<String, Object> body = mapOf(own);
        assertEquals(pdfId, body.get("docId"));
        assertNotNull(body.get("url"), "属主路径预签名直链照常");
    }

    @Test
    @DisplayName("缺口2：GET /api/docs/{id}/content 同口径——非属主 404 先于格式校验；属主 200")
    void contentScopedToRequester() throws Exception {
        Inv foreignMd = invoke("GET", "/api/docs/{id}/content", null, Map.of("id", mdId), null, "u2");
        assertEquals(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, foreignMd.code(), "u2 读 u1 MD 正文=404");

        // PDF 目标：属主校验先于「仅 MD」格式校验——非属主仍 404（不是 400）
        Inv foreignPdf = invoke("GET", "/api/docs/{id}/content", null, Map.of("id", pdfId), null, "u2");
        assertEquals(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, foreignPdf.code(), "非属主=404 先于格式校验");

        Inv own = invoke("GET", "/api/docs/{id}/content", null, Map.of("id", mdId), null, "u1");
        assertEquals(200, own.httpStatus(), "u1 读自己 MD 正文不受影响");
        Map<String, Object> body = mapOf(own);
        assertEquals("网络配置手册", body.get("title"));
        assertTrue(String.valueOf(body.get("text")).contains("WiFi"), "正文内容照常返回");
    }

    // ---------- 缺口3：块文档 GET/PUT 属主口径 ----------

    @Test
    @DisplayName("缺口3：GET /api/docs/block/{id}——u2 读 u1 块文档=404；u1=200")
    void blockDocReadScopedToRequester() throws Exception {
        Inv foreign = invoke("GET", "/api/docs/block/{id}", null, Map.of("id", blockId), null, "u2");
        assertEquals(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, foreign.code(), "u2 读 u1 块文档=404");

        Inv own = invoke("GET", "/api/docs/block/{id}", null, Map.of("id", blockId), null, "u1");
        assertEquals(200, own.httpStatus(), "u1 读自己块文档不受影响");
        assertNotNull(mapOf(own).get("blocks"), "属主路径 blocks 照常返回");
    }

    @Test
    @DisplayName("缺口3：PUT /api/docs/block/{id}——u2 改 u1 块文档=404 且零写入；u1 更新照常")
    void blockDocUpdateScopedToOwner() throws Exception {
        Inv foreign = invoke("PUT", "/api/docs/block/{id}", null, Map.of("id", blockId),
                "{\"version\":1,\"title\":\"被劫持的标题\"}", "u2");
        assertEquals(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, foreign.code(), "u2 改 u1 块文档=404");
        BlockDoc after = data.mapper(com.bb_docs.hermitix.docs.mapper.BlockDocMapper.class).findById(blockId);
        assertEquals("服务器架设手册", after.getTitle(), "越权请求不得写入");
        assertEquals(1L, after.getVersion(), "越权请求 version 不得递增");

        Inv own = invoke("PUT", "/api/docs/block/{id}", null, Map.of("id", blockId),
                "{\"version\":1,\"title\":\"修订稿\"}", "u1");
        assertEquals(200, own.httpStatus(), "u1 更新自己块文档不受影响");
        BlockDoc updated = data.mapper(com.bb_docs.hermitix.docs.mapper.BlockDocMapper.class).findById(blockId);
        assertEquals("修订稿", updated.getTitle());
        assertEquals(2L, updated.getVersion(), "乐观锁 version 照常递增");
    }

    // ---------- 域内审计新缺口：标签写=属主 ----------

    @Test
    @DisplayName("审计新缺口：PUT/DELETE /api/docs/tags/tree/{id}——u2 改/删 u1 标签=404 且零写入；u1 照常")
    void tagWriteScopedToOwner() throws Exception {
        Inv foreignRename = invoke("PUT", "/api/docs/tags/tree/{id}", null, Map.of("id", u1TagId),
                "{\"name\":\"被劫持\"}", "u2");
        assertEquals(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, foreignRename.code(), "u2 改 u1 标签=404");
        assertEquals("网络", data.mapper(com.bb_docs.hermitix.docs.mapper.DocTagMapper.class).findById(u1TagId).getName(),
                "越权重命名不得写入");

        Inv foreignDelete = invoke("DELETE", "/api/docs/tags/tree/{id}", null, Map.of("id", u1TagId), null, "u2");
        assertEquals(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, foreignDelete.code(), "u2 删 u1 标签=404");
        assertNotNull(data.mapper(com.bb_docs.hermitix.docs.mapper.DocTagMapper.class).findById(u1TagId),
                "他人标签不得被删");

        Inv ownRename = invoke("PUT", "/api/docs/tags/tree/{id}", null, Map.of("id", u1TagId),
                "{\"name\":\"网络技术\"}", "u1");
        assertEquals(200, ownRename.httpStatus(), "u1 重命名自己标签不受影响");
        assertEquals("网络技术", data.mapper(com.bb_docs.hermitix.docs.mapper.DocTagMapper.class).findById(u1TagId).getName());

        Inv ownDelete = invoke("DELETE", "/api/docs/tags/tree/{id}", null, Map.of("id", u1TagId), null, "u1");
        assertEquals(200, ownDelete.httpStatus(), "u1 删除自己标签不受影响");
        assertNull(data.mapper(com.bb_docs.hermitix.docs.mapper.DocTagMapper.class).findById(u1TagId),
                "属主删除后行必须消失");
    }

    // ---------- 工具 ----------

    private Inv invoke(String method, String path, String query, Map<String, String> pathVars,
                       String bodyJson, String userId) throws Exception {
        DocsTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由未注册: " + method + " " + path);
        DocsTestExchange ex = new DocsTestExchange(method, path, query, pathVars, bodyJson);
        ex.attr(com.bb_docs.hermitix.docs.service.DocsGuard.PRINCIPAL_ATTR,
                DocsTestAuthService.principalOf(userId));
        try {
            route.handler().handle(ex);
        } catch (com.bb_docs.hermitix.server.api.http.ApiException failure) {
            return new Inv(failure.httpStatus(), failure.code(), failure.getMessage());
        }
        DocsTestExchange.CapturedResponse res = (DocsTestExchange.CapturedResponse) ex.response();
        return new Inv(res.status(), null, res.body());
    }

    @SuppressWarnings("unchecked")
    private List<DocItem> items(Inv inv) {
        Map<String, Object> body = (Map<String, Object>) inv.body();
        assertNotNull(body, "200 响应应有信封 data");
        return (List<DocItem>) body.get("items");
    }

    @SuppressWarnings("unchecked")
    private Map<String, Object> mapOf(Inv inv) {
        return (Map<String, Object>) inv.body();
    }

    private static String enc(String raw) {
        return java.net.URLEncoder.encode(raw, java.nio.charset.StandardCharsets.UTF_8);
    }

    private String seedDoc(String userId, String title, String format, String content) {
        DocItem d = new DocItem();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setFormat(format);
        d.setObjectKey("docs/" + userId + "/" + UUID.randomUUID() + "." + format);
        d.setFileSize(content == null ? 4096L : (long) content.length());
        d.setContentText(content);
        d.setCreatedAt(LocalDateTime.now());
        data.mapper(com.bb_docs.hermitix.docs.mapper.DocMapper.class).insert(d);
        return d.getId();
    }

    private String seedBlockDoc(String userId, String title) {
        BlockDoc d = new BlockDoc();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setBlocksJson("[{\"id\":\"b1\",\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"正文\"}]}]");
        d.setContentText("正文");
        d.setCreatedAt(LocalDateTime.now());
        d.setUpdatedAt(LocalDateTime.now());
        d.setVersion(1L);
        data.mapper(com.bb_docs.hermitix.docs.mapper.BlockDocMapper.class).insert(d);
        return d.getId();
    }

    private String seedTag(String userId, String name) {
        com.bb_docs.hermitix.docs.model.DocTag t = new com.bb_docs.hermitix.docs.model.DocTag();
        t.setId(UUID.randomUUID().toString());
        t.setUserId(userId);
        t.setName(name);
        t.setCreatedAt(LocalDateTime.now());
        data.mapper(com.bb_docs.hermitix.docs.mapper.DocTagMapper.class).insert(t);
        return t.getId();
    }
}
