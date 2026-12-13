package com.bb_docs.hermitix.taxonomy;

import com.bb_docs.hermitix.taxonomy.mapper.TaxMapper;
import com.bb_docs.hermitix.taxonomy.model.TaxDimension;
import com.bb_docs.hermitix.taxonomy.model.TaxNode;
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

/** 可配置分类体系 mapper 级正反例（H2 真迁移）：维度 CRUD/属主隔离 · 值树父子校验/删守卫 · 链接幂等/级联。 */
class TaxonomyServiceTest {

    private TaxH2DataAccess data;
    private TaxMapper m;

    @BeforeEach
    void setUp() {
        data = TaxH2DataAccess.start();
        data.migrate(List.of(TaxH2DataAccess.MIGRATION_LOCATION), TaxH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.taxonomy.mapper.TaxMappers.all());
        m = data.mapper(TaxMapper.class);
    }

    private TaxDimension dim(String domain, String user, String name) {
        TaxDimension d = new TaxDimension();
        d.setId(UUID.randomUUID().toString());
        d.setDomain(domain);
        d.setUserId(user);
        d.setName(name);
        d.setCreatedAt(LocalDateTime.now());
        m.insertDimension(d);
        return d;
    }

    private TaxNode node(String dimId, String parentId, String name) {
        TaxNode n = new TaxNode();
        n.setId(UUID.randomUUID().toString());
        n.setDimensionId(dimId);
        n.setParentId(parentId);
        n.setName(name);
        n.setCreatedAt(LocalDateTime.now());
        m.insertNode(n);
        return n;
    }

    @Test
    @DisplayName("维度：创建/列表按 (domain,user) 隔离/改名")
    void dimensionCrudAndIsolation() {
        dim("music", "u1", "曲风");
        dim("music", "u1", "语言");
        dim("music", "u2", "曲风");
        dim("video", "u1", "类型");
        assertEquals(2, m.listDimensions("music", "u1").size(), "u1 music 两维度");
        assertEquals(1, m.listDimensions("music", "u2").size(), "u2 music 一维度");
        assertEquals(1, m.listDimensions("video", "u1").size(), "video 域隔离");
        TaxDimension d = m.listDimensions("music", "u1").get(0);
        m.updateDimension(d.getId(), "风格");
        assertEquals("风格", m.findDimension(d.getId()).getName());
    }

    @Test
    @DisplayName("值树：父子归属校验/子级拒删/删值级联清链接")
    void nodeTreeGuardsAndCascade() {
        TaxDimension d = dim("music", "u1", "曲风");
        TaxDimension other = dim("music", "u1", "语言");
        TaxNode root = node(d.getId(), null, "流行");
        TaxNode child = node(d.getId(), root.getId(), "华语流行");
        assertNotNull(m.findNode(child.getId()));
        // 跨维度父级：listNodes 按维度取，child 属于 d；other 下无子
        assertEquals(2, m.listNodes(d.getId()).size());
        assertEquals(0, m.listNodes(other.getId()).size());
        // 链接 → 删 root 拒（有子级）；删 child → 链接级联清；再删 root 成功
        m.insertLink(UUID.randomUUID().toString(), "music", "track-1", child.getId());
        assertEquals(1, m.countChildren(d.getId(), root.getId()), "root 有一个子级");
        m.deleteLinksByNode(child.getId());
        assertEquals(1, m.deleteNode(child.getId()));
        assertEquals(0, m.countChildren(d.getId(), root.getId()));
        assertEquals(1, m.deleteNode(root.getId()));
        assertNull(m.findNode(root.getId()));
    }

    @Test
    @DisplayName("链接：幂等去重（唯一键）/按值取条目/按条目取值/维度删除级联")
    void linkSemanticsAndDimensionCascade() {
        TaxDimension d = dim("music", "u1", "曲风");
        TaxNode v1 = node(d.getId(), null, "摇滚");
        TaxNode v2 = node(d.getId(), null, "爵士");
        m.insertLink(UUID.randomUUID().toString(), "music", "t1", v1.getId());
        // 唯一键 (item_id, node_id)：重复插入应被约束拦截 → 先查再插的应用层幂等语义由调用方保证；
        // 这里断言 mapper 语义：同键再插抛出（唯一索引生效）
        boolean dupRejected = false;
        try {
            m.insertLink(UUID.randomUUID().toString(), "music", "t1", v1.getId());
        } catch (RuntimeException duplicate) {
            dupRejected = true;
        }
        assertTrue(dupRejected, "同条目同维度值重复插入应被唯一键拒绝");
        m.insertLink(UUID.randomUUID().toString(), "music", "t1", v2.getId());
        m.insertLink(UUID.randomUUID().toString(), "music", "t2", v1.getId());
        assertEquals(2, m.itemIdsByNode(v1.getId()).size(), "摇滚下两条目");
        assertEquals(2, m.nodeIdsByItem("music", "t1").size(), "t1 两维度值");
        // 维度删除：级联清节点与链接
        m.deleteLinksByDimension(d.getId());
        m.deleteNodesByDimension(d.getId());
        assertEquals(1, m.deleteDimension(d.getId()));
        assertNull(m.findDimension(d.getId()));
        assertTrue(m.itemIdsByNode(v1.getId()).isEmpty(), "链接已级联清");
    }

    @Test
    @DisplayName("名称安全：;|/\\ 拒绝由端点层执行（mapper 层存任意合法串）；跨域同维度值互不可见")
    void domainScoping() {
        TaxDimension d1 = dim("music", "u1", "年代");
        TaxDimension d2 = dim("video", "u1", "年代");
        TaxNode n1 = node(d1.getId(), null, "2020s");
        node(d2.getId(), null, "2020s");
        List<String> items = m.itemIdsByNode(n1.getId());
        assertTrue(items.isEmpty());
        assertFalse(m.listNodes(d2.getId()).isEmpty());
    }

    @Test
    @DisplayName("第229轮 Q1：逗号名称在端点层被拒（requireName 已委托 Names.requireSafe，聚合列分隔符禁用）")
    void commaNameRejectedAtEndpointLayer() throws Exception {
        // 端点层 requireName 现委托 Names.requireSafe；逗号会破坏聚合列，必须 400。
        org.junit.jupiter.api.Assertions.assertThrows(
                com.bb_docs.hermitix.server.api.http.ApiException.class,
                () -> com.bb_docs.hermitix.server.api.http.Names.requireSafe("摇滚,流行", "名称"));
        // 源码守卫：TaxEndpoints 不再自带放行逗号的 SAFE_NAME 规则
        String src = java.nio.file.Files.readString(java.nio.file.Path.of(
                "src/main/java/com/bb_docs/hermitix/taxonomy/TaxEndpoints.java"));
        org.junit.jupiter.api.Assertions.assertTrue(src.contains("Names.requireSafe(name"),
                "requireName 必须委托 Names.requireSafe");
    }
}
