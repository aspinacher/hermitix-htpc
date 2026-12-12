package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.model.DocTag;

import org.junit.jupiter.api.Test;

import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/**
 * V3 标签多级树纯函数判据（DocsTagTree）：正反例全覆盖。
 */
class DocsTagTreeTest {

    private static DocTag tag(String id, String parentId, String name) {
        DocTag t = new DocTag();
        t.setId(id);
        t.setParentId(parentId);
        t.setName(name);
        return t;
    }

    @Test
    void buildsNestedTree() {
        List<DocTag> roots = DocsTagTree.buildTree(List.of(
            tag("root", null, "语言"), tag("java", "root", "Java"), tag("spring", "java", "Spring"),
            tag("root2", null, "工具")));
        assertEquals(2, roots.size(), "两个顶级标签");
        DocTag root = roots.stream().filter(t -> t.getId().equals("root")).findFirst().orElseThrow();
        assertEquals(1, root.getChildren().size(), "root 下一个子标签");
        assertEquals("Spring", root.getChildren().get(0).getChildren().get(0).getName(), "三级链完整");
    }

    @Test
    void orphanGoesToRoots() {
        List<DocTag> roots = DocsTagTree.buildTree(List.of(tag("x", "ghost", "孤儿子标签")));
        assertEquals(1, roots.size(), "孤儿必须仍可见（禁丢）");
        assertEquals("x", roots.get(0).getId());
    }

    @Test
    void depthOfAndCycleGuard() {
        Map<String, DocTag> byId = new HashMap<>();
        DocTag a = tag("a", null, "A");
        DocTag b = tag("b", "a", "B");
        DocTag c = tag("c", "b", "C");
        byId.put("a", a); byId.put("b", b); byId.put("c", c);
        assertEquals(0, DocsTagTree.depthOf(a, byId), "顶级深度 0");
        assertEquals(2, DocsTagTree.depthOf(c, byId), "三级深度 2");
        // 反例：环（a.parent=b, b.parent=c, c.parent=a）→ 64 步上限必须收敛
        a.setParentId("c");
        assertEquals(64, DocsTagTree.depthOf(a, byId), "环必须被 64 步上限收敛（禁死循环）");
    }

    @Test
    void emptyAndNull() {
        assertTrue(DocsTagTree.buildTree(List.of()).isEmpty(), "空列表→空森林");
        assertTrue(DocsTagTree.buildTree(null).isEmpty(), "null→空森林（禁 NPE）");
    }
}
