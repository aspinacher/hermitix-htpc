package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.BlockDocMapper;
import com.bb_docs.hermitix.docs.mapper.DocsMappers;
import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** docs/10 V-D1（BD-1）：块式文档 mapper 全链路（H2 真实迁移 V1+V2）：创建→读回→更新（版本冲突）→删除→列表。 */
class BlockDocTest {

    private static final ObjectMapper JSON = new ObjectMapper();

    /** BlockNote 形状样例：含 id/type/props 元数据 + 嵌套 content 文本 + 表格 cell，验证 content_text 提取语义 */
    private static final String SAMPLE_BLOCKS = """
            [
              {"id":"b1","type":"heading","props":{"level":1,"textColor":"default","backgroundColor":"default"},
               "content":[{"type":"text","text":"服务器架设手册","styles":{}}]},
              {"id":"b2","type":"paragraph","content":[{"type":"text","text":"第一步 安装系统","styles":{}}]},
              {"id":"b3","type":"table","content":{"rows":[
                 [{"type":"cell","content":[{"type":"text","text":"端口"}]},
                  {"type":"cell","content":[{"type":"text","text":"8080"}]}]]}}
            ]
            """;

    private DocsH2DataAccess data;
    private BlockDocMapper blocks;

    @BeforeEach
    void setUp() {
        data = DocsH2DataAccess.start();
        data.migrate(List.of(DocsH2DataAccess.MIGRATION_LOCATION), DocsH2DataAccess.HISTORY_TABLE);
        data.registerMappers(DocsMappers.all());
        blocks = data.mapper(BlockDocMapper.class);
    }

    private BlockDoc newDoc(String userId, String title, LocalDateTime updated) {
        BlockDoc d = new BlockDoc();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setBlocksJson(SAMPLE_BLOCKS);
        d.setContentText("服务器架设手册\n第一步 安装系统\n端口\n8080");
        d.setCreatedAt(LocalDateTime.now());
        d.setUpdatedAt(updated);
        d.setVersion(1L);
        return d;
    }

    @Test
    @DisplayName("创建→读回：全字段映射（含 version=1 默认、blocks_json 原样）")
    void createAndReadBack() {
        BlockDoc d = newDoc("u1", "服务器手册", LocalDateTime.now());
        assertEquals(1, blocks.insert(d));

        BlockDoc back = blocks.findById(d.getId());
        assertNotNull(back, "插入后应可读回");
        assertEquals(d.getId(), back.getId());
        assertEquals("u1", back.getUserId());
        assertEquals("服务器手册", back.getTitle());
        assertEquals(SAMPLE_BLOCKS, back.getBlocksJson(), "blocks_json 原样存取");
        assertEquals("服务器架设手册\n第一步 安装系统\n端口\n8080", back.getContentText());
        assertEquals(1L, back.getVersion());
        assertNotNull(back.getCreatedAt());
        assertNotNull(back.getUpdatedAt());
        assertNull(blocks.findById("no-such-id"), "不存在的 id 返回 null");
    }

    @Test
    @DisplayName("更新：version 匹配 1 行、version+1、字段刷新；陈旧 version 0 行（冲突语义）")
    void updateWithOptimisticLock() {
        BlockDoc d = newDoc("u1", "初稿", LocalDateTime.now());
        blocks.insert(d);

        BlockDoc patch = new BlockDoc();
        patch.setId(d.getId());
        patch.setTitle("修订稿");
        patch.setBlocksJson("[{\"id\":\"x\",\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"新正文\"}]}]");
        patch.setContentText("新正文");
        patch.setUpdatedAt(LocalDateTime.now());
        patch.setVersion(1L);
        assertEquals(1, blocks.update(patch), "version 匹配应更新 1 行");

        BlockDoc after = blocks.findById(d.getId());
        assertEquals(2L, after.getVersion(), "命中后 version 自增");
        assertEquals("修订稿", after.getTitle());
        assertTrue(after.getBlocksJson().contains("新正文"));
        assertTrue(!after.getUpdatedAt().isBefore(after.getCreatedAt()), "updated_at 刷新");

        patch.setVersion(1L); // 陈旧版本再提交
        assertEquals(0, blocks.update(patch), "陈旧 version 应 0 行（端点层转 409）");
        assertEquals(2L, blocks.findById(d.getId()).getVersion(), "冲突后 version 不变");

        patch.setVersion(2L);
        assertEquals(1, blocks.update(patch), "当前 version 再次提交成功");
        assertEquals(3L, blocks.findById(d.getId()).getVersion());
    }

    @Test
    @DisplayName("删除：命中 1 行且读回为 null；重复删除 0 行")
    void deleteRemoves() {
        BlockDoc d = newDoc("u1", "待删", LocalDateTime.now());
        blocks.insert(d);
        assertEquals(1, blocks.delete(d.getId()));
        assertNull(blocks.findById(d.getId()));
        assertEquals(0, blocks.delete(d.getId()), "重复删除 0 行");
    }

    @Test
    @DisplayName("列表：listByUser 按用户隔离且 updated_at 倒序")
    void listByUserOrderedDesc() {
        LocalDateTime base = LocalDateTime.now();
        BlockDoc d1 = newDoc("u1", "第一个", base);
        BlockDoc d2 = newDoc("u1", "第二个", base.plusSeconds(10));
        BlockDoc d3 = newDoc("u2", "别人的", base);
        blocks.insert(d1);
        blocks.insert(d2);
        blocks.insert(d3);

        List<BlockDoc> mine = blocks.listByUser("u1");
        assertEquals(2, mine.size());
        assertEquals(List.of("第二个", "第一个"), mine.stream().map(BlockDoc::getTitle).toList(), "updated_at 倒序");

        // 更新 d1（updated_at 跳到最晚）→ 回到列表首位
        BlockDoc patch = new BlockDoc();
        patch.setId(d1.getId());
        patch.setTitle("第一个");
        patch.setBlocksJson(SAMPLE_BLOCKS);
        patch.setContentText("x");
        patch.setUpdatedAt(base.plusSeconds(100));
        patch.setVersion(1L);
        assertEquals(1, blocks.update(patch));
        assertEquals(List.of("第一个", "第二个"), blocks.listByUser("u1").stream().map(BlockDoc::getTitle).toList());

        assertEquals(1, blocks.listByUser("u2").size(), "用户隔离");
        assertEquals(0, blocks.listByUser("ghost").size());
    }

    @Test
    @DisplayName("content_text 提取：递归拼字符串值，跳过 id/type/textColor/backgroundColor 元数据键")
    void extractPlainTextFromBlocks() throws Exception {
        Object parsed = JSON.readValue(SAMPLE_BLOCKS, Object.class);
        String text = DocsEndpoints.extractText(parsed);
        assertEquals("服务器架设手册\n第一步 安装系统\n端口\n8080", text);
        assertFalse(text.contains("heading"), "不混入块类型名");
        assertFalse(text.contains("b1"), "不混入块 id");
        assertFalse(text.contains("default"), "不混入 props 颜色元数据");
        assertNull(DocsEndpoints.extractText(List.of()), "空 blocks → null");
        assertNull(DocsEndpoints.extractText(null), "null → null");
    }
}
