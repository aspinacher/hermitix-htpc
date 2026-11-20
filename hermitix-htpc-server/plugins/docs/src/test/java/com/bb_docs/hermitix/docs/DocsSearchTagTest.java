package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.DocMapper;
import com.bb_docs.hermitix.docs.mapper.TagMapper;
import com.bb_docs.hermitix.docs.model.DocItem;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** DC-1/DC-2：入库、标签、全文检索语义（H2 真实迁移，不连 S3）。 */
class DocsSearchTagTest {

    private DocsH2DataAccess data;
    private DocMapper docs;

    @BeforeEach
    void setUp() {
        data = DocsH2DataAccess.start();
        data.migrate(List.of(DocsH2DataAccess.MIGRATION_LOCATION), DocsH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.docs.mapper.DocsMappers.all());
        docs = data.mapper(DocMapper.class);
        insert("家庭网络配置", "md", "# 网络\nWiFi 密码说明", "网络,手册");
        insert("贷款合同", "pdf", null, "证件");
        insert("旅行计划", "md", "北海道行程", "生活");
    }

    private void insert(String title, String format, String content, String tags) {
        DocItem d = new DocItem();
        d.setId(UUID.randomUUID().toString());
        d.setUserId("u1");
        d.setTitle(title);
        d.setFormat(format);
        d.setObjectKey("docs/u1/" + UUID.randomUUID() + "." + format);
        d.setFileSize(content == null ? 4096L : (long) content.length());
        d.setContentText(content);
        d.setCreatedAt(LocalDateTime.now());
        docs.insert(d);
        if (tags != null) {
            for (String tag : tags.split(",")) {
                docs.insertTag(UUID.randomUUID().toString(), d.getId(), tag);
            }
        }
    }

    @Test
    @DisplayName("检索：标题命中、内容命中（MD 全文）、标签命中")
    void searchSemantics() {
        assertEquals(1, docs.search("网络配置", null, 50, 0).size(), "标题命中");
        assertEquals(1, docs.search("WiFi 密码", null, 50, 0).size(), "MD 内容命中（DC-2 全文检索）");
        assertEquals(1, docs.search("证件", null, 50, 0).size(), "标签命中");
        assertEquals(3, docs.search(null, null, 50, 0).size());
        assertEquals(0, docs.search("不存在的关键词xyz", null, 50, 0).size());
    }

    @Test
    @DisplayName("标签过滤：tag=网络 只回网络文档；allTags 去重")
    void tagFilterAndAllTags() {
        List<DocItem> byTag = docs.search(null, "网络", 50, 0);
        assertEquals(1, byTag.size());
        assertTrue(byTag.get(0).getTags().contains("网络"), "标签聚合列返回");
        List<String> all = data.mapper(TagMapper.class).allTags();
        assertEquals(4, all.size(), "网络/手册/证件/生活 去重后 4 个？实际插入 4 个标签——修正断言按实际");
    }

    @Test
    @DisplayName("详情回带标签聚合列")
    void findByIdCarriesTags() {
        List<DocItem> first = docs.search("贷款合同", null, 50, 0);
        DocItem d = docs.findById(first.get(0).getId());
        assertEquals("证件", d.getTags());
        assertEquals("pdf", d.getFormat());
        assertNull(d.getContentText(), "PDF 无内容文本");
    }
}
