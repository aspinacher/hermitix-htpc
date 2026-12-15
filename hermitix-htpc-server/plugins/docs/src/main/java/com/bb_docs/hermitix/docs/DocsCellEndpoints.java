package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.BlockDocMapper;
import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.service.DocsGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 表格单元格编辑路由（OFF-16；O9 承接=「O1.4 table 写路径（块内事务）」的服务端数据面）。
 * DocsEndpoints 已较大——本类承载全部新逻辑，由 DocsEndpoints.register 装配；认证沿用 DocsGuard。
 *
 * <p>契约：PUT /api/docs/block/{id}/cell，体 {blockId,row,col,version, content|cell 恰一}。
 * 与客户端表格渲染的契约（BlockNote 形状，BlockDocTest 样例同构）：
 * 表格块 {id,type:"table",content:{rows:[[{type:"cell",content:[inline...]}...]]}}；
 * content=替换该单元格 inline 内容数组（保留原 cell 其余属性）；cell=整体替换 cell 对象。
 * 定位=块 id + (row,col) 路径；version 乐观锁（冲突 409，同 PUT /api/docs/block/{id} 口径）；
 * 行列增删/列宽/公式子集不在此端点——客户端走整文档 PUT（既有契约），本端点只承担单元格值写入。
 *
 * <p>行越界/列越界/非表格块/结构非法 → 422；块不存在/非属主/已删（回收站） → 404；缺字段 → 400。
 */
final class DocsCellEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    private DocsCellEndpoints() {
    }

    static void register(Router router, DocsEndpoints.Ctx c) {
        Middleware guard = DocsGuard.guard(c.auth());
        router.put("/api/docs/block/{id}/cell", guard, e -> editCell(e, c));
    }

    private static void editCell(HttpExchange e, DocsEndpoints.Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        String docId = e.request().pathVar("id");
        if (docId == null || docId.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 doc id");
        }
        BlockDocMapper mapper = c.data().mapper(BlockDocMapper.class);
        BlockDoc existing = mapper.findById(docId.trim());
        if (existing == null || existing.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "块式文档不存在: " + docId);
        }
        if (!userId.equals(existing.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "块式文档不存在: " + docId);
        }
        Map<String, Object> body = readJsonBody(e);
        Long version = longOf(body.get("version"));
        if (version == null) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 version（乐观锁）");
        }
        String blockId = stringOf(body.get("blockId"));
        if (blockId == null || blockId.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 blockId（目标表格块 id）");
        }
        Integer row = intOfValue(body.get("row"));
        if (row == null || row < 0) {
            throw new ApiException(ErrorCode.VALIDATION, "row 非法（须为非负整数）");
        }
        Integer col = intOfValue(body.get("col"));
        if (col == null || col < 0) {
            throw new ApiException(ErrorCode.VALIDATION, "col 非法（须为非负整数）");
        }
        boolean hasContent = body.containsKey("content");
        boolean hasCell = body.containsKey("cell");
        if (hasContent == hasCell) {
            throw new ApiException(ErrorCode.VALIDATION, "content 与 cell 必须恰提供其一");
        }

        // 顶层结构双形状支持：裸数组 [blocks...] 或 {version,doc_id,blocks:[...]}（卷1 O1.4 草案形状）
        Object parsed;
        try {
            parsed = JSON.readValue(existing.getBlocksJson(), Object.class);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.INTERNAL, "blocks JSON 解析失败: " + failure.getMessage());
        }
        List<Object> blocks = blocksOf(parsed);
        if (blocks == null) {
            throw new ApiException(ErrorCode.VALIDATION, "blocks 结构非法（须为块数组或含 blocks 数组的对象）");
        }
        Map<String, Object> target = null;
        for (Object item : blocks) {
            if (item instanceof Map<?, ?> m && blockId.trim().equals(String.valueOf(m.get("id")))) {
                @SuppressWarnings("unchecked")
                Map<String, Object> cast = (Map<String, Object>) m;
                target = cast;
                break;
            }
        }
        if (target == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "块不存在: " + blockId);
        }
        if (!"table".equals(String.valueOf(target.get("type")))) {
            throw new ApiException(ErrorCode.VALIDATION, "目标块不是表格块（type=table）");
        }
        Object contentObj = target.get("content");
        List<Object> rows = null;
        if (contentObj instanceof Map<?, ?> cm) {
            Object rowsRaw = ((Map<String, Object>) cm).get("rows");
            if (rowsRaw instanceof List<?> rl) {
                @SuppressWarnings("unchecked")
                List<Object> cast = (List<Object>) rl;
                rows = cast;
            }
        }
        if (rows == null) {
            throw new ApiException(ErrorCode.VALIDATION, "表格块无 rows 结构（content.rows 须为数组）");
        }
        if (row >= rows.size()) {
            throw new ApiException(ErrorCode.VALIDATION, "row 越界（0.." + (rows.size() - 1) + "，共 " + rows.size() + " 行）");
        }
        if (!(rows.get(row) instanceof List<?>)) {
            throw new ApiException(ErrorCode.VALIDATION, "row 结构非法（每行须为单元格数组）");
        }
        @SuppressWarnings("unchecked")
        List<Object> cells = (List<Object>) rows.get(row);
        if (col >= cells.size()) {
            throw new ApiException(ErrorCode.VALIDATION, "col 越界（0.." + (cells.size() - 1) + "，该行共 " + cells.size() + " 格）");
        }

        // 新单元格：content=保留原 cell 属性只换 inline 内容；cell=整体替换
        Object newCell;
        if (hasCell) {
            Object cellRaw = body.get("cell");
            if (!(cellRaw instanceof Map<?, ?>)) {
                throw new ApiException(ErrorCode.VALIDATION, "cell 必须为 JSON 对象");
            }
            newCell = cellRaw;
        } else {
            Object contentRaw = body.get("content");
            if (!(contentRaw instanceof List<?>)) {
                throw new ApiException(ErrorCode.VALIDATION, "content 必须为 JSON 数组（inline 节点）");
            }
            Map<String, Object> merged = cells.get(col) instanceof Map<?, ?> old
                    ? new LinkedHashMap<>((Map<String, Object>) old)
                    : new LinkedHashMap<>();
            merged.put("type", "cell");
            merged.put("content", contentRaw);
            newCell = merged;
        }
        cells.set(col, newCell);

        // 重算 content_text + 乐观锁更新（复用既有 BlockDocMapper.update：WHERE version 匹配，0 行=冲突）
        BlockDoc d = new BlockDoc();
        d.setId(existing.getId());
        d.setUserId(existing.getUserId());
        d.setTitle(existing.getTitle());
        d.setBlocksJson(writeJson(parsed));
        d.setContentText(DocsEndpoints.extractText(parsed));
        d.setUpdatedAt(LocalDateTime.now());
        d.setVersion(version);
        int affected = mapper.update(d);
        if (affected == 0) {
            throw new ApiException(ErrorCode.CONFLICT, "版本冲突（提交 version=" + version + "，服务端已更新），请刷新后重试");
        }
        e.response().json(200, blockView(mapper.findById(existing.getId())));
    }

    // ---------- 工具 ----------

    /** 顶层双形状取块数组（就地引用——调用方原地修改后回写整个 parsed 即持久生效）。 */
    @SuppressWarnings("unchecked")
    private static List<Object> blocksOf(Object parsed) {
        if (parsed instanceof List<?> list) {
            return (List<Object>) list;
        }
        if (parsed instanceof Map<?, ?> map && map.get("blocks") instanceof List<?> blocks) {
            return (List<Object>) blocks;
        }
        return null;
    }

    /** 与 DocsEndpoints.blockApi(withBlocks=true) 同形状（独立成类避免跨文件可见性扩散）。 */
    private static Map<String, Object> blockView(BlockDoc d) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", d.getId());
        out.put("userId", d.getUserId());
        out.put("title", d.getTitle());
        try {
            out.put("blocks", JSON.readValue(d.getBlocksJson(), Object.class));
        } catch (Exception failure) {
            out.put("blocks", List.of());
        }
        out.put("contentText", d.getContentText());
        out.put("version", d.getVersion());
        out.put("createdAt", d.getCreatedAt());
        out.put("updatedAt", d.getUpdatedAt());
        return out;
    }

    private static Map<String, Object> readJsonBody(HttpExchange e) {
        byte[] raw = e.request().body();
        if (raw == null || raw.length == 0) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空（需 JSON）");
        }
        try {
            return JSON.readValue(raw, new com.fasterxml.jackson.core.type.TypeReference<Map<String, Object>>() { });
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体 JSON 解析失败: " + failure.getMessage());
        }
    }

    private static String writeJson(Object value) {
        try {
            return JSON.writeValueAsString(value);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.INTERNAL, "blocks JSON 序列化失败: " + failure.getMessage());
        }
    }

    private static String stringOf(Object v) {
        return v == null ? null : String.valueOf(v);
    }

    private static Long longOf(Object v) {
        if (v == null) {
            return null;
        }
        if (v instanceof Number n) {
            return n.longValue();
        }
        try {
            return Long.parseLong(String.valueOf(v).trim());
        } catch (NumberFormatException nfe) {
            return null;
        }
    }

    private static Integer intOfValue(Object v) {
        if (v == null) {
            return null;
        }
        if (v instanceof Number n) {
            // 小数截断前拒收（row/col 语义只认整数）
            double dbl = n.doubleValue();
            if (dbl != Math.rint(dbl)) {
                return null;
            }
            return n.intValue();
        }
        try {
            return Integer.parseInt(String.valueOf(v).trim());
        } catch (NumberFormatException nfe) {
            return null;
        }
    }
}
