package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.BlockDocMapper;
import com.bb_docs.hermitix.docs.mapper.DocAnnotationMapper;
import com.bb_docs.hermitix.docs.mapper.DocMapper;
import com.bb_docs.hermitix.docs.mapper.DocTrashMapper;
import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.model.DocItem;
import com.bb_docs.hermitix.docs.service.DocsConfig;
import com.bb_docs.hermitix.docs.service.DocsGuard;
import com.bb_docs.hermitix.docs.service.DocsStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.time.Duration;
import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * OFF-25 回收站（端点级，H2+Flyway V1~V7 真实迁移，存储=降级实例——软删/还原/列表不触碰存储；
 * 文档彻底删在降级存储下断 502，成功路径见服务级断言）：软删元数据/浏览面隐藏/还原往返/批量部分成功/
 * 属主权限/到期清理边界/清空/级联/迁移列存在。形态对齐 VisionTrashTest 先例。
 */
class DocsTrashTest {

    private static final String SAMPLE_BLOCKS = """
            [{"id":"b1","type":"paragraph","content":[{"type":"text","text":"正文"}]}]
            """;

    private DocsH2DataAccess data;
    private DocsTestRouter router;

    record Inv(int status, Object body) {
    }

    @BeforeEach
    void setUp() {
        data = DocsH2DataAccess.start();
        data.migrate(List.of(DocsH2DataAccess.MIGRATION_LOCATION), DocsH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.docs.mapper.DocsMappers.all());
        router = new DocsTestRouter();
        DocsEndpoints.register(router, new DocsEndpoints.Ctx(data, DocsConfig.empty(),
                DocsStorage.degraded(DocsConfig.empty()), new DocsTestAuthService(), false, null, null));
    }

    // ---------- 工具 ----------

    private Inv invoke(String method, String template, String query, Map<String, String> pathVars,
                       String bodyJson, String userId) throws Exception {
        DocsTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由未注册: " + method + " " + template);
        DocsTestExchange ex = new DocsTestExchange(method, template, query, pathVars, bodyJson);
        if (userId != null) {
            ex.attr(DocsGuard.PRINCIPAL_ATTR, DocsTestAuthService.principalOf(userId));
        }
        try {
            route.handler().handle(ex);
        } catch (ApiException failure) {
            // 宿主等价：业务异常 → 错误信封状态码（测试以 httpStatus 断言正反路径）
            return new Inv(failure.httpStatus(), failure.getMessage());
        }
        DocsTestExchange.CapturedResponse res = (DocsTestExchange.CapturedResponse) ex.response();
        return new Inv(res.status(), res.body());
    }

    @SuppressWarnings("unchecked")
    private Map<String, Object> mapOf(Object body) {
        return (Map<String, Object>) body;
    }

    @SuppressWarnings("unchecked")
    private List<Map<String, Object>> listOf(Object body) {
        return (List<Map<String, Object>>) body;
    }

    private String seedDoc(String userId, String title) {
        DocItem d = new DocItem();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setFormat("md");
        d.setObjectKey("docs/" + userId + "/" + UUID.randomUUID() + ".md");
        d.setFileSize(10L);
        d.setContentText("正文");
        d.setCreatedAt(LocalDateTime.now());
        data.mapper(DocMapper.class).insert(d);
        data.mapper(DocMapper.class).insertTag(UUID.randomUUID().toString(), d.getId(), "手册");
        return d.getId();
    }

    private String seedBlockDoc(String userId, String title) {
        BlockDoc d = new BlockDoc();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setBlocksJson(SAMPLE_BLOCKS);
        d.setContentText("正文");
        d.setCreatedAt(LocalDateTime.now());
        d.setUpdatedAt(LocalDateTime.now());
        d.setVersion(1L);
        data.mapper(BlockDocMapper.class).insert(d);
        return d.getId();
    }

    private void setDeletedAt(String table, String id, LocalDateTime deletedAt) throws Exception {
        try (Connection conn = data.dataSource().getConnection();
             var st = conn.prepareStatement("UPDATE " + table + " SET deleted_at = ?, purge_after = ? WHERE id = ?")) {
            st.setObject(1, deletedAt);
            st.setObject(2, deletedAt.plusDays(30));
            st.setObject(3, id);
            st.executeUpdate();
        }
    }

    // ---------- 软删 ----------

    @Test
    @DisplayName("软删上传文档：200 trash 元数据；行/标签保留；列表/详情/预览/正文全部隐藏")
    @SuppressWarnings("unchecked")
    void softDeleteDoc_hidesFromBrowse() throws Exception {
        String docId = seedDoc("u1", "待删文档");
        Inv del = invoke("DELETE", "/api/docs/{id}", null, Map.of("id", docId), null, "u1");
        assertEquals(200, del.status());
        Map<String, Object> meta = mapOf(del.body());
        assertEquals(Boolean.TRUE, meta.get("deleted"));
        assertEquals("doc", meta.get("kind"));
        assertEquals(30, ((Number) meta.get("retentionDays")).intValue());
        LocalDateTime deletedAt = (LocalDateTime) meta.get("deletedAt");
        LocalDateTime purgeAfter = (LocalDateTime) meta.get("purgeAfter");
        assertEquals(30, Duration.between(deletedAt, purgeAfter).toDays(), "purge_after=deleted_at+30d");

        DocItem row = data.mapper(DocTrashMapper.class).findDoc(docId);
        assertNotNull(row, "软删不删行（延迟清理）");
        assertNotNull(row.getDeletedAt());

        Inv list = invoke("GET", "/api/docs", null, null, null, "u1");
        List<Map<String, Object>> items = listOf(mapOf(list.body()).get("items"));
        assertTrue(items.stream().noneMatch(m -> docId.equals(m.get("id"))), "列表隐藏");
        assertEquals(404, invoke("GET", "/api/docs/{id}", null, Map.of("id", docId), null, "u1").status());
        assertEquals(404, invoke("GET", "/api/docs/{id}/preview", null, Map.of("id", docId), null, "u1").status());
        assertEquals(404, invoke("GET", "/api/docs/{id}/content", null, Map.of("id", docId), null, "u1").status());
    }

    @Test
    @DisplayName("软删块文档：属主 200；非属主 404（行为变更：此前知 id 即可删）；列表/详情/更新隐藏")
    void softDeleteBlockDoc_ownerScoped() throws Exception {
        String blockId = seedBlockDoc("u1", "块文档");
        String otherId = seedBlockDoc("u2", "别人的块文档");

        Inv crossUser = invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", otherId), null, "u1");
        assertEquals(404, crossUser.status(), "非属主删除 → 404（越权面封堵）");
        assertNotNull(data.mapper(BlockDocMapper.class).findById(otherId), "他人块文档未被动");

        Inv del = invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", blockId), null, "u1");
        assertEquals(200, del.status());
        assertEquals("block", mapOf(del.body()).get("kind"));
        assertNotNull(data.mapper(BlockDocMapper.class).findById(blockId).getDeletedAt());

        Inv list = invoke("GET", "/api/docs/block", null, null, null, "u1");
        assertTrue(listOf(mapOf(list.body()).get("items")).stream().noneMatch(m -> blockId.equals(m.get("id"))),
                "块文档列表隐藏");
        assertEquals(404, invoke("GET", "/api/docs/block/{id}", null, Map.of("id", blockId), null, "u1").status());
        assertEquals(404, invoke("PUT", "/api/docs/block/{id}", null, Map.of("id", blockId),
                "{\"version\":1,\"title\":\"x\",\"blocks\":[]}", "u1").status());
    }

    // ---------- 还原往返 ----------

    @Test
    @DisplayName("还原往返（文档）：回收站可见 → restore → 内容/标签完整回位")
    @SuppressWarnings("unchecked")
    void restoreRoundTripDoc() throws Exception {
        String docId = seedDoc("u1", "还原文档");
        invoke("DELETE", "/api/docs/{id}", null, Map.of("id", docId), null, "u1");

        Inv trashList = invoke("GET", "/api/docs/trash", null, null, null, "u1");
        assertEquals(200, trashList.status());
        Map<String, Object> out = mapOf(trashList.body());
        List<Map<String, Object>> items = listOf(out.get("items"));
        assertEquals(1, items.size());
        Map<String, Object> item = items.get(0);
        assertEquals(docId, item.get("id"));
        assertEquals("doc", item.get("kind"));
        assertEquals("还原文档", item.get("title"));
        assertEquals(30, ((Number) item.get("daysLeft")).intValue(), "剩余天数倒计时");
        assertEquals(1, ((Number) out.get("total")).intValue());

        Inv restored = invoke("POST", "/api/docs/trash/restore", null, null,
                "{\"ids\":[\"" + docId + "\"]}", "u1");
        assertEquals(200, restored.status());
        assertEquals(List.of(docId), listOf(mapOf(restored.body()).get("restored")));

        Inv got = invoke("GET", "/api/docs/{id}", null, Map.of("id", docId), null, "u1");
        assertEquals(200, got.status());
        Map<String, Object> dto = mapOf(got.body());
        assertEquals("还原文档", dto.get("title"));
        assertEquals(List.of("手册"), dto.get("tags"), "标签未脱链（软删不解绑）");
        Inv content = invoke("GET", "/api/docs/{id}/content", null, Map.of("id", docId), null, "u1");
        assertEquals(200, content.status());
        assertEquals("正文", mapOf(content.body()).get("text"));
        Inv afterRestore = invoke("GET", "/api/docs/trash", null, null, null, "u1");
        assertTrue(((List<?>) mapOf(afterRestore.body()).get("items")).isEmpty(), "还原后回收站清空");
    }

    @Test
    @DisplayName("还原往返（块文档）：版本/块结构原样回位")
    void restoreRoundTripBlock() throws Exception {
        String blockId = seedBlockDoc("u1", "块文档");
        invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", blockId), null, "u1");
        Inv restored = invoke("POST", "/api/docs/trash/restore", null, null,
                "{\"ids\":[\"" + blockId + "\"]}", "u1");
        assertEquals(List.of(blockId), listOf(mapOf(restored.body()).get("restored")));
        Inv got = invoke("GET", "/api/docs/block/{id}", null, Map.of("id", blockId), null, "u1");
        assertEquals(200, got.status());
        Map<String, Object> dto = mapOf(got.body());
        assertEquals(1, ((Number) dto.get("version")).intValue(), "版本原样");
        assertNotNull(dto.get("blocks"));
    }

    @Test
    @DisplayName("批量还原部分成功：已删属主→restored；不存在/他人/未删→unknown")
    void restorePartialSuccess() throws Exception {
        String trashed = seedDoc("u1", "已删");
        String active = seedDoc("u1", "未删");
        String otherTrashed = seedDoc("u2", "别人的已删");
        invoke("DELETE", "/api/docs/{id}", null, Map.of("id", trashed), null, "u1");
        invoke("DELETE", "/api/docs/{id}", null, Map.of("id", otherTrashed), null, "u2");

        Inv restored = invoke("POST", "/api/docs/trash/restore", null, null,
                "{\"ids\":[\"" + trashed + "\",\"no-such-id\",\"" + otherTrashed + "\",\"" + active + "\"]}", "u1");
        assertEquals(200, restored.status());
        Map<String, Object> out = mapOf(restored.body());
        assertEquals(List.of(trashed), listOf(out.get("restored")));
        assertEquals(3, listOf(out.get("unknown")).size());
        assertEquals(1, ((Number) out.get("restoredCount")).intValue());

        Inv emptyIds = invoke("POST", "/api/docs/trash/restore", null, null, "{\"ids\":[]}", "u1");
        assertEquals(400, emptyIds.status());
    }

    // ---------- 彻底删 ----------

    @Test
    @DisplayName("彻底删块文档：204 + 行消失 + 批注级联清；降级存储不阻断块文档路径")
    void purgeBlockDoc_noStorageDependency() throws Exception {
        String blockId = seedBlockDoc("u1", "块文档");
        String annId = seedAnnotationOnBlock(blockId, "u1");
        invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", blockId), null, "u1");

        Inv purged = invoke("DELETE", "/api/docs/trash/{id}", null, Map.of("id", blockId), null, "u1");
        assertEquals(204, purged.status());
        assertNull(purged.body());
        assertNull(data.mapper(BlockDocMapper.class).findById(blockId));
        assertNull(data.mapper(DocAnnotationMapper.class).findById(annId), "批注级联清");
    }

    @Test
    @DisplayName("彻底删文档：降级存储 → 502（对象不可删）；非回收站内/非属主 → 404")
    void purgeDoc_degradedStorageAndGuards() throws Exception {
        String docId = seedDoc("u1", "文档");
        invoke("DELETE", "/api/docs/{id}", null, Map.of("id", docId), null, "u1");
        Inv purged = invoke("DELETE", "/api/docs/trash/{id}", null, Map.of("id", docId), null, "u1");
        assertEquals(502, purged.status(), "降级存储 → EXTERNAL");
        assertNotNull(data.mapper(DocTrashMapper.class).findDoc(docId), "失败后行保留");

        String active = seedDoc("u1", "未删文档");
        assertEquals(404, invoke("DELETE", "/api/docs/trash/{id}", null, Map.of("id", active), null, "u1").status(),
                "未进回收站 → 404");
        String otherTrashed = seedDoc("u2", "别人的");
        invoke("DELETE", "/api/docs/{id}", null, Map.of("id", otherTrashed), null, "u2");
        assertEquals(404, invoke("DELETE", "/api/docs/trash/{id}", null, Map.of("id", otherTrashed), null, "u1").status(),
                "非属主 → 404（不可见=不存在）");
    }

    // ---------- 清空 ----------

    @Test
    @DisplayName("清空：仅本人已删项；他人不受影响（纯块文档路径不依赖存储）")
    @SuppressWarnings("unchecked")
    void purgeAll_onlyOwnItems() throws Exception {
        String mine1 = seedBlockDoc("u1", "我的块文档一");
        String mine2 = seedBlockDoc("u1", "我的块文档二");
        String theirs = seedBlockDoc("u2", "别人的块文档");
        invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", mine1), null, "u1");
        invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", mine2), null, "u1");
        invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", theirs), null, "u2");

        Inv purged = invoke("DELETE", "/api/docs/trash", null, null, null, "u1");
        assertEquals(200, purged.status());
        Map<String, Object> out = mapOf(purged.body());
        assertEquals(2, ((Number) out.get("purgedCount")).intValue());
        List<String> purgedIds = (List<String>) out.get("purgedIds");
        assertTrue(purgedIds.contains(mine1) && purgedIds.contains(mine2));
        assertNull(data.mapper(BlockDocMapper.class).findById(mine1));
        assertNull(data.mapper(BlockDocMapper.class).findById(mine2));
        assertNotNull(data.mapper(BlockDocMapper.class).findById(theirs), "他人项保留");
    }

    @Test
    @DisplayName("清空含文档项而存储降级 → 502 快速失败（不做半清，全部保留）")
    void purgeAll_degradedStorageFailsBeforePurging() throws Exception {
        String mineDoc = seedDoc("u1", "我的文档");
        String mineBlock = seedBlockDoc("u1", "我的块文档");
        invoke("DELETE", "/api/docs/{id}", null, Map.of("id", mineDoc), null, "u1");
        invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", mineBlock), null, "u1");

        Inv purged = invoke("DELETE", "/api/docs/trash", null, null, null, "u1");
        assertEquals(502, purged.status(), "存储不可用 → EXTERNAL");
        assertNotNull(data.mapper(DocTrashMapper.class).findDoc(mineDoc), "半清禁止：文档保留");
        assertNotNull(data.mapper(BlockDocMapper.class).findById(mineBlock), "半清禁止：块文档保留");
    }

    // ---------- 到期清理 ----------

    @Test
    @DisplayName("到期清理边界：到期块文档清、未到期不动、到期文档降级存储计 failed；列表惰性清理不报错")
    @SuppressWarnings("unchecked")
    void purgeExpired_boundary() throws Exception {
        String expiredBlock = seedBlockDoc("u1", "到期块");
        String freshBlock = seedBlockDoc("u1", "未到期块");
        String expiredDoc = seedDoc("u1", "到期文档");
        invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", expiredBlock), null, "u1");
        invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", freshBlock), null, "u1");
        invoke("DELETE", "/api/docs/{id}", null, Map.of("id", expiredDoc), null, "u1");
        LocalDateTime past = LocalDateTime.now().minusDays(31);
        setDeletedAt("docs_block_doc", expiredBlock, past);
        setDeletedAt("docs_document", expiredDoc, past);

        Inv purged = invoke("POST", "/api/docs/trash/purge-expired", null, null, null, "u1");
        assertEquals(200, purged.status());
        Map<String, Object> out = mapOf(purged.body());
        assertTrue(((List<String>) out.get("purgedIds")).contains(expiredBlock), "到期块文档已清");
        assertEquals(1, ((Number) out.get("failedCount")).intValue(), "降级存储下到期文档计 failed");
        assertNull(data.mapper(BlockDocMapper.class).findById(expiredBlock));
        assertNotNull(data.mapper(BlockDocMapper.class).findById(freshBlock), "未到期不动");
        assertNotNull(data.mapper(DocTrashMapper.class).findDoc(expiredDoc), "存储降级 → 行保留");

        // 列表读路径：惰性清理失败不阻断（吞错）
        Inv list = invoke("GET", "/api/docs/trash", null, null, null, "u1");
        assertEquals(200, list.status());
    }

    // ---------- 列表分页 ----------

    @Test
    @DisplayName("回收站列表：两族合并 deleted_at 倒序 + limit/offset/total")
    @SuppressWarnings("unchecked")
    void trashListMergedPagination() throws Exception {
        String d1 = seedDoc("u1", "文档一");
        String d2 = seedDoc("u1", "文档二");
        String b1 = seedBlockDoc("u1", "块文档");
        invoke("DELETE", "/api/docs/{id}", null, Map.of("id", d1), null, "u1");
        invoke("DELETE", "/api/docs/{id}", null, Map.of("id", d2), null, "u1");
        invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", b1), null, "u1");

        Inv page1 = invoke("GET", "/api/docs/trash", "limit=2", null, null, "u1");
        Map<String, Object> out1 = mapOf(page1.body());
        assertEquals(3, ((Number) out1.get("total")).intValue());
        assertEquals(2, listOf(out1.get("items")).size());
        Inv page2 = invoke("GET", "/api/docs/trash", "limit=2&offset=2", null, null, "u1");
        Map<String, Object> out2 = mapOf(page2.body());
        assertEquals(1, listOf(out2.get("items")).size());
        java.util.Set<String> kinds = new java.util.HashSet<>();
        for (Map<String, Object> m : listOf(out1.get("items"))) {
            kinds.add((String) m.get("kind"));
        }
        for (Map<String, Object> m : listOf(out2.get("items"))) {
            kinds.add((String) m.get("kind"));
        }
        assertEquals(java.util.Set.of("doc", "block"), kinds, "两实体族合并展示");
    }

    // ---------- 迁移列 ----------

    @Test
    @DisplayName("V7 迁移：两表 deleted_at/purge_after 列存在")
    void migrationColumnsExist() throws Exception {
        for (String table : List.of("DOCS_DOCUMENT", "DOCS_BLOCK_DOC")) {
            try (Connection conn = data.dataSource().getConnection();
                 var st = conn.prepareStatement(
                         "SELECT COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_NAME = ?")) {
                st.setString(1, table);
                try (var rs = st.executeQuery()) {
                    StringBuilder cols = new StringBuilder();
                    while (rs.next()) {
                        cols.append(rs.getString(1)).append(',');
                    }
                    assertTrue(cols.toString().contains("DELETED_AT"), table + " deleted_at 列存在");
                    assertTrue(cols.toString().contains("PURGE_AFTER"), table + " purge_after 列存在");
                }
            }
        }
    }

    // ---------- 内部工具 ----------

    private String seedAnnotationOnBlock(String blockId, String userId) {
        var am = data.mapper(DocAnnotationMapper.class);
        var a = new com.bb_docs.hermitix.docs.model.DocAnnotation();
        a.setId(UUID.randomUUID().toString());
        a.setUserId(userId);
        a.setBlockDocId(blockId);
        a.setAnchorKind("block");
        a.setAnchor("{\"blockId\":\"b1\"}");
        a.setResolved(Boolean.FALSE);
        a.setCreatedAt(LocalDateTime.now());
        a.setUpdatedAt(LocalDateTime.now());
        a.setRev(1L);
        am.insert(a);
        return a.getId();
    }
}
