package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.DocMapper;
import com.bb_docs.hermitix.docs.model.DocItem;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 第252轮：删除文档（审核暴露的缺口）——真删 + 标签解绑 + 边界。 */
class DocsDeleteTest {

    private DocsH2DataAccess data;
    private DocMapper docs;
    private String docId;

    @BeforeEach
    void setUp() {
        data = DocsH2DataAccess.start();
        data.migrate(List.of(DocsH2DataAccess.MIGRATION_LOCATION), DocsH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.docs.mapper.DocsMappers.all());
        docs = data.mapper(DocMapper.class);
        DocItem d = new DocItem();
        docId = UUID.randomUUID().toString();
        d.setId(docId);
        d.setUserId("u1");
        d.setTitle("待删除文档");
        d.setFormat("md");
        d.setObjectKey("docs/u1/" + docId + ".md");
        d.setFileSize(12L);
        d.setContentText("正文");
        d.setCreatedAt(LocalDateTime.now());
        docs.insert(d);
        docs.insertTag(UUID.randomUUID().toString(), docId, "网络");
        docs.insertTag(UUID.randomUUID().toString(), docId, "手册");
    }

    @Test
    @DisplayName("第252轮：删除后文档行消失、标签关联一并清除")
    void deleteRemovesDocAndTags() {
        assertEquals(2, docs.deleteTags(docId), "必须先解绑两行标签关联");
        assertEquals(1, docs.delete(docId), "删除必须命中一行");
        assertNull(docs.findById(docId), "删除后 findById 必须为 null");
    }

    @Test
    @DisplayName("第252轮：删除幂等边界——不存在的 id 返回 0 行")
    void deleteMissingIsZeroRows() {
        assertEquals(0, docs.delete("no-such-doc"), "删不存在的 id 不得误报命中");
        assertNotNull(docs.findById(docId), "不得波及其他文档");
    }
}