package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.BlockDocMapper;
import com.bb_docs.hermitix.docs.mapper.DocAnnotationMapper;
import com.bb_docs.hermitix.docs.mapper.DocMapper;
import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.model.DocAnnotation;
import com.bb_docs.hermitix.docs.model.DocItem;
import com.bb_docs.hermitix.docs.service.DocsConfig;
import com.bb_docs.hermitix.docs.service.DocsGuard;
import com.bb_docs.hermitix.docs.service.DocsStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.time.LocalDateTime;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * OFF-14 批注（端点级，H2+Flyway V1~V7 真实迁移）：创建/查重 422/锚校验/属主隔离（A 读 B 404，§O5.5）/
 * 键集分页/ LWW 更新/软删幂等/到期清理/401 守卫。
 */
class DocsAnnotationTest {

    private static final String SAMPLE_BLOCKS = """
            [{"id":"b1","type":"heading","content":[{"type":"text","text":"手册"}]}],
            {"id":"b2","type":"paragraph","content":[{"type":"text","text":"第一步"}]}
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

    private Inv invoke(String method, String path, String query, Map<String, String> pathVars,
                       String bodyJson, String userId) throws Exception {
        DocsTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由未注册: " + method + " " + path);
        DocsTestExchange ex = new DocsTestExchange(method, path, query, pathVars, bodyJson);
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

    private String seedBlockDoc(String userId, String title) {
        BlockDoc d = new BlockDoc();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setBlocksJson(SAMPLE_BLOCKS);
        d.setContentText("手册\n第一步");
        d.setCreatedAt(LocalDateTime.now());
        d.setUpdatedAt(LocalDateTime.now());
        d.setVersion(1L);
        data.mapper(BlockDocMapper.class).insert(d);
        return d.getId();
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
        return d.getId();
    }

    private String createBody(String targetField, String targetId, String anchorKind, String anchorJson) {
        return "{\"" + targetField + "\":\"" + targetId + "\",\"anchorKind\":\"" + anchorKind + "\",\"anchor\":" + anchorJson + "}";
    }

    // ---------- 创建 ----------

    @Test
    @DisplayName("创建（块文档目标）：200 全字段 DTO + rev=1 + 落库；anchor 解析回对象")
    void createOnBlockDoc_returnsDtoAndPersists() throws Exception {
        String blockId = seedBlockDoc("u1", "手册");
        Inv inv = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId, "block", "{\"blockId\":\"b2\",\"offset\":0}"), "u1");
        assertEquals(200, inv.status());
        Map<String, Object> dto = mapOf(inv.body());
        assertNotNull(dto.get("id"));
        assertEquals("u1", dto.get("userId"));
        assertNull(dto.get("docId"));
        assertEquals(blockId, dto.get("blockDocId"));
        assertEquals("block", dto.get("anchorKind"));
        assertTrue(dto.get("anchor") instanceof Map, "anchor 解析回 JSON 对象");
        assertEquals("b2", mapOf(dto.get("anchor")).get("blockId"));
        assertEquals(Boolean.FALSE, dto.get("resolved"));
        assertEquals(1, ((Number) dto.get("rev")).intValue());
        DocAnnotation row = data.mapper(DocAnnotationMapper.class).findById((String) dto.get("id"));
        assertNotNull(row);
        assertEquals("u1", row.getUserId());
        assertEquals(1L, row.getRev());
        assertNull(row.getDeletedAt());
    }

    @Test
    @DisplayName("创建（上传文档目标）：200；form_field 锚型合法")
    void createOnUploadDoc_ok() throws Exception {
        String docId = seedDoc("u1", "证件扫描件");
        Inv inv = invoke("POST", "/api/docs/annotation", null, null,
                createBody("docId", docId, "form_field", "{\"field\":\"expiry\"}"), "u1");
        assertEquals(200, inv.status());
        assertEquals(docId, mapOf(inv.body()).get("docId"));
    }

    @Test
    @DisplayName("重复创建：同用户同目标同锚（空白差异）→ 422；不同用户同锚不冲突")
    void duplicateAnchor_returns422() throws Exception {
        String blockId = seedBlockDoc("u1", "手册");
        String body = createBody("blockDocId", blockId, "block", "{\"blockId\":\"b2\",\"offset\":0}");
        assertEquals(200, invoke("POST", "/api/docs/annotation", null, null, body, "u1").status());
        // 语义等价但空白不同 → 规范串一致 → 422
        Inv dup = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId, "block", "{ \"blockId\" : \"b2\", \"offset\" : 0 }"), "u1");
        assertEquals(422, dup.status());
        // 不同用户同锚（各自目标）→ 不冲突
        String blockId2 = seedBlockDoc("u2", "手册");
        assertEquals(200, invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId2, "block", "{\"blockId\":\"b2\",\"offset\":0}"), "u2").status());
    }

    @Test
    @DisplayName("创建边界：锚型非法/锚非对象/缺锚/无目标/双目标/color 超长 → 422/400")
    void createInvalidInputs() throws Exception {
        String blockId = seedBlockDoc("u1", "手册");
        Inv badKind = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId, "ink", "{\"blockId\":\"b2\"}"), "u1");
        assertEquals(422, badKind.status());
        Inv nonObject = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId, "block", "\"just-a-string\""), "u1");
        assertEquals(422, nonObject.status());
        Inv noAnchor = invoke("POST", "/api/docs/annotation", null, null,
                "{\"blockDocId\":\"" + blockId + "\",\"anchorKind\":\"block\"}", "u1");
        assertEquals(400, noAnchor.status());
        Inv noTarget = invoke("POST", "/api/docs/annotation", null, null,
                "{\"anchorKind\":\"block\",\"anchor\":{\"blockId\":\"b2\"}}", "u1");
        assertEquals(400, noTarget.status());
        Inv bothTargets = invoke("POST", "/api/docs/annotation", null, null,
                "{\"docId\":\"d1\",\"blockDocId\":\"" + blockId + "\",\"anchorKind\":\"block\",\"anchor\":{}}", "u1");
        assertEquals(422, bothTargets.status());
        Inv longColor = invoke("POST", "/api/docs/annotation", null, null,
                "{\"blockDocId\":\"" + blockId + "\",\"anchorKind\":\"block\",\"anchor\":{},\"color\":\"very-long-color-value\"}", "u1");
        assertEquals(422, longColor.status());
    }

    @Test
    @DisplayName("目标不可见 → 404：不存在/他人文档/回收站内文档")
    void targetNotVisible_returns404() throws Exception {
        Inv missing = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", "no-such-block", "block", "{}"), "u1");
        assertEquals(404, missing.status());
        String otherBlock = seedBlockDoc("u2", "别人的");
        Inv crossUser = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", otherBlock, "block", "{}"), "u1");
        assertEquals(404, crossUser.status(), "不可见=不存在（§O5.5 越权教训对照）");
        String ownBlock = seedBlockDoc("u1", "自己的");
        assertEquals(200, invoke("DELETE", "/api/docs/block/{id}", null, Map.of("id", ownBlock), null, "u1").status());
        Inv trashed = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", ownBlock, "block", "{}"), "u1");
        assertEquals(404, trashed.status(), "回收站内文档不可挂新批注");
    }

    // ---------- 属主隔离 ----------

    @Test
    @DisplayName("属主隔离：B 列表不可见 A 的批注；B 改/删 A 的批注 404；B 同锚自建放行")
    void userIsolation() throws Exception {
        String blockId1 = seedBlockDoc("u1", "A 的手册");
        String blockId2 = seedBlockDoc("u2", "B 的手册");
        Inv created = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId1, "block", "{\"blockId\":\"b2\"}"), "u1");
        String annId = (String) mapOf(created.body()).get("id");

        Inv bList = invoke("GET", "/api/docs/annotation", null, null, null, "u2");
        assertEquals(200, bList.status());
        List<?> bItems = (List<?>) mapOf(bList.body()).get("items");
        assertTrue(bItems.isEmpty(), "B 看不到 A 的批注");

        Inv bUpdate = invoke("PUT", "/api/docs/annotation/{id}", null, Map.of("id", annId), "{\"body\":\"x\"}", "u2");
        assertEquals(404, bUpdate.status());
        Inv bDelete = invoke("DELETE", "/api/docs/annotation/{id}", null, Map.of("id", annId), null, "u2");
        assertEquals(404, bDelete.status());

        // A 的批注仍在（B 的写未得逞）
        assertNotNull(data.mapper(DocAnnotationMapper.class).findById(annId));
        assertNull(data.mapper(DocAnnotationMapper.class).findById(annId).getDeletedAt());
        // B 用同一锚在自己的文档上创建 → 放行（查重用户作用域）
        assertEquals(200, invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId2, "block", "{\"blockId\":\"b2\"}"), "u2").status());
    }

    // ---------- 列表分页 ----------

    @Test
    @DisplayName("列表：doc_id 过滤 + 键集游标翻页（5 条 limit=2 三页，无重无漏；非法游标 400）")
    @SuppressWarnings("unchecked")
    void listFilterAndCursorPagination() throws Exception {
        String blockId = seedBlockDoc("u1", "手册");
        for (int i = 0; i < 5; i++) {
            Inv seed = invoke("POST", "/api/docs/annotation", null, null,
                    createBody("blockDocId", blockId, "block", "{\"blockId\":\"b2\",\"offset\":" + i + "}"), "u1");
            assertEquals(200, seed.status());
        }
        Set<String> seen = new HashSet<>();
        String cursor = null;
        int pages = 0;
        do {
            String query = "block_doc_id=" + blockId + "&limit=2" + (cursor == null ? "" : "&cursor=" + cursor);
            Inv page = invoke("GET", "/api/docs/annotation", query, null, null, "u1");
            assertEquals(200, page.status());
            Map<String, Object> out = mapOf(page.body());
            List<Map<String, Object>> items = (List<Map<String, Object>>) out.get("items");
            for (Map<String, Object> item : items) {
                assertTrue(seen.add((String) item.get("id")), "跨页不得重复");
            }
            cursor = (String) out.get("nextCursor");
            pages++;
            assertTrue(pages <= 10, "防死循环");
        } while (cursor != null);
        assertEquals(5, seen.size(), "5 条批注全部翻出");

        // doc_id 过滤：块文档批注不出现在 doc_id 过滤结果
        Inv docFiltered = invoke("GET", "/api/docs/annotation", "doc_id=nope", null, null, "u1");
        assertTrue(((List<?>) mapOf(docFiltered.body()).get("items")).isEmpty());

        Inv badCursor = invoke("GET", "/api/docs/annotation", "cursor=!!!not-base64!!!", null, null, "u1");
        assertEquals(400, badCursor.status());
    }

    // ---------- LWW 更新 ----------

    @Test
    @DisplayName("LWW 更新：无版本锁 rev 单调 +1；空更新 400；锚非对象 422；已删批注 PUT 404")
    void lwwUpdate() throws Exception {
        String blockId = seedBlockDoc("u1", "手册");
        Inv created = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId, "block", "{\"blockId\":\"b2\"}"), "u1");
        String annId = (String) mapOf(created.body()).get("id");

        Inv up1 = invoke("PUT", "/api/docs/annotation/{id}", null, Map.of("id", annId),
                "{\"body\":\"这里要改\",\"color\":\"yellow\",\"resolved\":true}", "u1");
        assertEquals(200, up1.status());
        Map<String, Object> dto1 = mapOf(up1.body());
        assertEquals(2, ((Number) dto1.get("rev")).intValue(), "rev 单调 +1（无 409 版本锁）");
        assertEquals("这里要改", dto1.get("body"));
        assertEquals("yellow", dto1.get("color"));
        assertEquals(Boolean.TRUE, dto1.get("resolved"));

        Inv up2 = invoke("PUT", "/api/docs/annotation/{id}", null, Map.of("id", annId),
                "{\"body\":\"再改\"}", "u1");
        assertEquals(3, ((Number) mapOf(up2.body()).get("rev")).intValue());

        Inv empty = invoke("PUT", "/api/docs/annotation/{id}", null, Map.of("id", annId), "{}", "u1");
        assertEquals(400, empty.status());
        Inv badAnchor = invoke("PUT", "/api/docs/annotation/{id}", null, Map.of("id", annId),
                "{\"anchor\":42}", "u1");
        assertEquals(422, badAnchor.status());

        invoke("DELETE", "/api/docs/annotation/{id}", null, Map.of("id", annId), null, "u1");
        Inv afterDelete = invoke("PUT", "/api/docs/annotation/{id}", null, Map.of("id", annId),
                "{\"body\":\"x\"}", "u1");
        assertEquals(404, afterDelete.status());
    }

    // ---------- 软删 ----------

    @Test
    @DisplayName("软删：200 元数据 + 列表隐藏 + 幂等（重复删返回原 deletedAt）")
    @SuppressWarnings("unchecked")
    void deleteSoftDeleteIdempotent() throws Exception {
        String blockId = seedBlockDoc("u1", "手册");
        Inv created = invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId, "block", "{\"blockId\":\"b2\"}"), "u1");
        String annId = (String) mapOf(created.body()).get("id");

        Inv del = invoke("DELETE", "/api/docs/annotation/{id}", null, Map.of("id", annId), null, "u1");
        assertEquals(200, del.status());
        Map<String, Object> meta = mapOf(del.body());
        assertEquals(Boolean.TRUE, meta.get("deleted"));
        assertNotNull(meta.get("deletedAt"));
        assertEquals(30, ((Number) meta.get("retentionDays")).intValue(), "默认保留期 30 天");
        assertNotNull(data.mapper(DocAnnotationMapper.class).findById(annId).getDeletedAt());

        Inv list = invoke("GET", "/api/docs/annotation", null, null, null, "u1");
        assertTrue(((List<?>) mapOf(list.body()).get("items")).isEmpty(), "已删批注列表隐藏");

        Inv again = invoke("DELETE", "/api/docs/annotation/{id}", null, Map.of("id", annId), null, "u1");
        assertEquals(200, again.status());
        assertEquals(meta.get("deletedAt"), mapOf(again.body()).get("deletedAt"), "幂等：重复删返回原时点");
    }

    // ---------- 到期清理 ----------

    @Test
    @DisplayName("到期批注：deleted_at 超保留期 → purge-expired 物理清；未到期不动")
    void expiredAnnotationPurged() throws Exception {
        String blockId = seedBlockDoc("u1", "手册");
        String annId = (String) mapOf(invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId, "block", "{\"blockId\":\"b2\"}"), "u1").body()).get("id");
        String freshId = (String) mapOf(invoke("POST", "/api/docs/annotation", null, null,
                createBody("blockDocId", blockId, "block", "{\"blockId\":\"b1\"}"), "u1").body()).get("id");
        invoke("DELETE", "/api/docs/annotation/{id}", null, Map.of("id", annId), null, "u1");
        invoke("DELETE", "/api/docs/annotation/{id}", null, Map.of("id", freshId), null, "u1");
        // 把到期项拨到 40 天前（超 30 天保留期）；fresh 保持当前时点
        try (Connection conn = data.dataSource().getConnection();
             var st = conn.prepareStatement("UPDATE docs_annotation SET deleted_at = ? WHERE id = ?")) {
            st.setObject(1, LocalDateTime.now().minusDays(40));
            st.setObject(2, annId);
            assertEquals(1, st.executeUpdate());
        } catch (java.sql.SQLException failure) {
            throw new IllegalStateException(failure);
        }
        Inv purged = invoke("POST", "/api/docs/trash/purge-expired", null, null, null, "u1");
        assertEquals(200, purged.status());
        assertNull(data.mapper(DocAnnotationMapper.class).findById(annId), "到期批注物理清");
        assertNotNull(data.mapper(DocAnnotationMapper.class).findById(freshId), "未到期批注不动");
    }

    // ---------- 401 守卫 ----------

    @Test
    @DisplayName("401：无 Authorization 头且无 token 查询参数 → DocsGuard 拒绝")
    void guardWithoutCredentials_401() {
        var guard = DocsGuard.guard(new DocsTestAuthService());
        DocsTestExchange ex = new DocsTestExchange("GET", "/api/docs/annotation", null, null, null);
        ApiException failure = assertThrows(ApiException.class, () -> guard.handle(ex, chain -> {
            throw new IllegalStateException("不应放行");
        }));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
    }
}
