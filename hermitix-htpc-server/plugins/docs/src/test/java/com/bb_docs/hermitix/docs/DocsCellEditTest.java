package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.BlockDocMapper;
import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.service.DocsConfig;
import com.bb_docs.hermitix.docs.service.DocsGuard;
import com.bb_docs.hermitix.docs.service.DocsStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * OFF-16 表格单元格编辑（端点级，H2+Flyway V1~V7 真实迁移）：单元格内容写入（路径定位）/cell 整体替换/
 * 属性保留/越界与结构错误 422/乐观锁 409/属主与回收站 404/顶层双形状/缺字段 400。
 */
class DocsCellEditTest {

    /** BlockNote 形状样例（与 BlockDocTest 同构）：b3 为 1×2 表格块（行内两格）。 */
    private static final String CELL_A =
            "[{\"type\":\"cell\",\"content\":[{\"type\":\"text\",\"text\":\"端口\"}]}]";
    private static final String CELL_B =
            "[{\"type\":\"cell\",\"content\":[{\"type\":\"text\",\"text\":\"8080\"}]}]";
    private static final String SAMPLE_BLOCKS =
            "[{\"id\":\"b3\",\"type\":\"table\",\"content\":{\"rows\":[" + CELL_A + "," + CELL_B + "]}}]";

    private static final String CELL_PATH = "/api/docs/block/{id}/cell";
    private static final com.fasterxml.jackson.databind.ObjectMapper JSON =
            new com.fasterxml.jackson.databind.ObjectMapper();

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

    private Inv invoke(String method, String template, Map<String, String> pathVars, String bodyJson, String userId) throws Exception {
        DocsTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由未注册: " + method + " " + template);
        DocsTestExchange ex = new DocsTestExchange(method, template, null, pathVars, bodyJson);
        if (userId != null) {
            ex.attr(DocsGuard.PRINCIPAL_ATTR, DocsTestAuthService.principalOf(userId));
        }
        try {
            route.handler().handle(ex);
        } catch (ApiException failure) {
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

    private String seedBlockDoc(String userId, String blocksJson) {
        BlockDoc d = new BlockDoc();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle("表格文档");
        d.setBlocksJson(blocksJson);
        try {
            d.setContentText(DocsEndpoints.extractText(JSON.readValue(blocksJson, Object.class)));
        } catch (Exception failure) {
            throw new IllegalStateException(failure);
        }
        d.setCreatedAt(LocalDateTime.now());
        d.setUpdatedAt(LocalDateTime.now());
        d.setVersion(1L);
        data.mapper(BlockDocMapper.class).insert(d);
        return d.getId();
    }

    private String cellBody(String docId, String blockId, int row, int col, Object contentOrCell, boolean wholeCell, long version) {
        String payload = wholeCell
                ? "\"cell\":" + contentOrCell
                : "\"content\":" + contentOrCell;
        return "{\"blockId\":\"" + blockId + "\",\"row\":" + row + ",\"col\":" + col + ",\"version\":" + version + "," + payload + "}";
    }

    @SuppressWarnings("unchecked")
    private Map<String, Object> blocksOf(Map<String, Object> docDto) {
        return mapOf(listOf(docDto.get("blocks")).get(0));
    }

    @SuppressWarnings("unchecked")
    private Object cellAt(Map<String, Object> docDto, int row, int col) {
        Map<String, Object> table = blocksOf(docDto);
        Map<String, Object> content = mapOf(table.get("content"));
        List<Object> rows = (List<Object>) content.get("rows");
        List<Object> cells = (List<Object>) rows.get(row);
        return cells.get(col);
    }

    // ---------- 正常路径 ----------

    @Test
    @DisplayName("单元格内容写入：路径定位替换 + version+1 + contentText 重提取 + 读回一致")
    @SuppressWarnings("unchecked")
    void editCellContent_updatesValueAndVersion() throws Exception {
        String docId = seedBlockDoc("u1", SAMPLE_BLOCKS);
        Inv inv = invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "b3", 0, 0, "[{\"type\":\"text\",\"text\":\"9090\"}]", false, 1), "u1");
        assertEquals(200, inv.status());
        Map<String, Object> dto = mapOf(inv.body());
        assertEquals(2, ((Number) dto.get("version")).intValue(), "乐观锁命中 version+1");
        Map<String, Object> cell = mapOf(cellAt(dto, 0, 0));
        assertEquals("cell", cell.get("type"));
        assertEquals("9090", mapOf(listOf(cell.get("content")).get(0)).get("text"));
        assertTrue(((String) dto.get("contentText")).contains("9090"), "content_text 重提取");

        Inv got = invoke("GET", "/api/docs/block/{id}", Map.of("id", docId), null, "u1");
        assertEquals(200, got.status());
        Map<String, Object> gotCell = mapOf(cellAt(mapOf(got.body()), 0, 0));
        assertEquals("9090", mapOf(listOf(gotCell.get("content")).get(0)).get("text"), "读回一致");
    }

    @Test
    @DisplayName("content 写入保留原 cell 其余属性；cell 整体替换则丢弃旧属性")
    @SuppressWarnings("unchecked")
    void cellPropMergeAndWholeReplace() throws Exception {
        String rich = """
                [{"id":"b3","type":"table","content":{"rows":[
                   [{"type":"cell","backgroundColor":"yellow","content":[{"type":"text","text":"旧"}]}]
                   ]}}]""";
        String docId = seedBlockDoc("u1", rich);
        // content 路径：backgroundColor 保留
        Inv merged = invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "b3", 0, 0, "[{\"type\":\"text\",\"text\":\"新\"}]", false, 1), "u1");
        assertEquals(200, merged.status());
        Map<String, Object> cell = mapOf(cellAt(mapOf(merged.body()), 0, 0));
        assertEquals("yellow", cell.get("backgroundColor"), "content 写入保留原 cell 属性");
        // cell 路径：整体替换
        Inv whole = invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "b3", 0, 0, "{\"type\":\"cell\",\"content\":[{\"type\":\"text\",\"text\":\"替换\"}]}", true, 2), "u1");
        assertEquals(200, whole.status());
        Map<String, Object> replaced = mapOf(cellAt(mapOf(whole.body()), 0, 0));
        assertNullValue(replaced.get("backgroundColor"), "cell 整体替换丢弃旧属性");
    }

    private static void assertNullValue(Object v, String what) {
        if (v != null) {
            throw new AssertionError(what + "（实际: " + v + "）");
        }
    }

    // ---------- 边界与错误 ----------

    @Test
    @DisplayName("越界/结构错误 → 422：row/col 越界、负数、小数、非表格块、无 rows、content 非数组、cell 非对象")
    void structuralErrors_return422() throws Exception {
        String docId = seedBlockDoc("u1", SAMPLE_BLOCKS);
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "b3", 5, 0, "[]", false, 1), "u1").status(), "row 越界");
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "b3", 0, 9, "[]", false, 1), "u1").status(), "col 越界");
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", docId),
                "{\"blockId\":\"b3\",\"row\":-1,\"col\":0,\"version\":1,\"content\":[]}", "u1").status(), "负 row");
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", docId),
                "{\"blockId\":\"b3\",\"row\":1.5,\"col\":0,\"version\":1,\"content\":[]}", "u1").status(), "小数 row");
        // 非表格块：先造一个段落块文档
        String paraDoc = seedBlockDoc("u1",
                "[{\"id\":\"p1\",\"type\":\"paragraph\",\"content\":[]}]");
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", paraDoc),
                cellBody(paraDoc, "p1", 0, 0, "[]", false, 1), "u1").status(), "非表格块");
        // 无 rows 结构
        String noRows = seedBlockDoc("u1", "[{\"id\":\"b3\",\"type\":\"table\",\"content\":{}}]");
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", noRows),
                cellBody(noRows, "b3", 0, 0, "[]", false, 1), "u1").status(), "无 rows 结构");
        // content 非数组 / cell 非对象
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", docId),
                "{\"blockId\":\"b3\",\"row\":0,\"col\":0,\"version\":1,\"content\":\"text\"}", "u1").status());
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", docId),
                "{\"blockId\":\"b3\",\"row\":0,\"col\":0,\"version\":1,\"cell\":42}", "u1").status());
        // content 与 cell 双提供/双缺
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", docId),
                "{\"blockId\":\"b3\",\"row\":0,\"col\":0,\"version\":1,\"content\":[],\"cell\":{}}", "u1").status());
        assertEquals(422, invoke("PUT", CELL_PATH, Map.of("id", docId),
                "{\"blockId\":\"b3\",\"row\":0,\"col\":0,\"version\":1}", "u1").status());
    }

    @Test
    @DisplayName("缺字段 → 400：空体/缺 version/缺 blockId")
    void missingFields_return400() throws Exception {
        String docId = seedBlockDoc("u1", SAMPLE_BLOCKS);
        assertEquals(400, invoke("PUT", CELL_PATH, Map.of("id", docId), null, "u1").status(), "空体");
        assertEquals(400, invoke("PUT", CELL_PATH, Map.of("id", docId),
                "{\"blockId\":\"b3\",\"row\":0,\"col\":0,\"content\":[]}", "u1").status(), "缺 version");
        assertEquals(400, invoke("PUT", CELL_PATH, Map.of("id", docId),
                "{\"row\":0,\"col\":0,\"version\":1,\"content\":[]}", "u1").status(), "缺 blockId");
    }

    @Test
    @DisplayName("404：块不存在/文档不存在/非属主/回收站内文档")
    void notFoundPaths_return404() throws Exception {
        String docId = seedBlockDoc("u1", SAMPLE_BLOCKS);
        assertEquals(404, invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "no-such-block", 0, 0, "[]", false, 1), "u1").status(), "块不存在");
        assertEquals(404, invoke("PUT", CELL_PATH, Map.of("id", "no-such-doc"),
                cellBody("x", "b3", 0, 0, "[]", false, 1), "u1").status(), "文档不存在");
        String other = seedBlockDoc("u2", SAMPLE_BLOCKS);
        assertEquals(404, invoke("PUT", CELL_PATH, Map.of("id", other),
                cellBody(other, "b3", 0, 0, "[]", false, 1), "u1").status(), "非属主（不可见=不存在）");
        assertEquals(200, invoke("DELETE", "/api/docs/block/{id}", Map.of("id", docId), null, "u1").status());
        assertEquals(404, invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "b3", 0, 0, "[]", false, 1), "u1").status(), "回收站内文档");
    }

    @Test
    @DisplayName("乐观锁：陈旧 version → 409（与整文档 PUT 同口径）")
    void staleVersion_returns409() throws Exception {
        String docId = seedBlockDoc("u1", SAMPLE_BLOCKS);
        assertEquals(200, invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "b3", 0, 0, "[{\"type\":\"text\",\"text\":\"a\"}]", false, 1), "u1").status());
        Inv stale = invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "b3", 0, 0, "[{\"type\":\"text\",\"text\":\"b\"}]", false, 1), "u1");
        assertEquals(409, stale.status());
    }

    @Test
    @DisplayName("顶层包裹形状（卷1 O1.4：{version,doc_id,blocks:[...]}）同样支持且包裹保留")
    @SuppressWarnings("unchecked")
    void wrapperShape_supported() throws Exception {
        String wrapped = "{\"version\":1,\"doc_id\":\"d-1\",\"blocks\":" + SAMPLE_BLOCKS + "}";
        String docId = seedBlockDoc("u1", wrapped);
        Inv inv = invoke("PUT", CELL_PATH, Map.of("id", docId),
                cellBody(docId, "b3", 0, 0, "[{\"type\":\"text\",\"text\":\"包裹\"}]", false, 1), "u1");
        assertEquals(200, inv.status());
        String stored = data.mapper(BlockDocMapper.class).findById(docId).getBlocksJson();
        assertTrue(stored.contains("\"doc_id\":\"d-1\""), "顶层包裹结构保留");
        assertTrue(stored.contains("包裹"), "单元格写入生效");
    }
}
