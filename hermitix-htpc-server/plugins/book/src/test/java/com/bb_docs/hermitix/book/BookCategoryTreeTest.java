package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.model.BookCategory;

import org.junit.jupiter.api.Test;

import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/**
 * V2 书籍分类多级树纯函数判据（BookCategoryTree）：正反例全覆盖。
 */
class BookCategoryTreeTest {

    private static BookCategory cat(String id, String parentId, String name) {
        BookCategory c = new BookCategory();
        c.setId(id);
        c.setParentId(parentId);
        c.setName(name);
        return c;
    }

    @Test
    void buildsNestedTree() {
        List<BookCategory> roots = BookCategoryTree.buildTree(List.of(
            cat("root", null, "文学"), cat("nov", "root", "小说"), cat("det", "nov", "推理"),
            cat("tech", null, "技术")));
        assertEquals(2, roots.size(), "两个顶级分类");
        BookCategory root = roots.stream().filter(c -> c.getId().equals("root")).findFirst().orElseThrow();
        assertEquals(1, root.getChildren().size(), "root 下一个子分类");
        assertEquals("推理", root.getChildren().get(0).getChildren().get(0).getName(), "三级链完整");
    }

    @Test
    void orphanGoesToRoots() {
        List<BookCategory> roots = BookCategoryTree.buildTree(List.of(cat("x", "ghost", "孤儿子分类")));
        assertEquals(1, roots.size(), "孤儿必须仍可见（禁丢）");
        assertEquals("x", roots.get(0).getId());
    }

    @Test
    void depthOfAndCycleGuard() {
        Map<String, BookCategory> byId = new HashMap<>();
        BookCategory a = cat("a", null, "A");
        BookCategory b = cat("b", "a", "B");
        BookCategory c = cat("c", "b", "C");
        byId.put("a", a); byId.put("b", b); byId.put("c", c);
        assertEquals(0, BookCategoryTree.depthOf(a, byId), "顶级深度 0");
        assertEquals(2, BookCategoryTree.depthOf(c, byId), "三级深度 2");
        // 反例：环必须被 64 步上限收敛
        a.setParentId("c");
        assertEquals(64, BookCategoryTree.depthOf(a, byId), "环必须被 64 步上限收敛（禁死循环）");
    }

    @Test
    void emptyAndNull() {
        assertTrue(BookCategoryTree.buildTree(List.of()).isEmpty(), "空列表→空森林");
        assertTrue(BookCategoryTree.buildTree(null).isEmpty(), "null→空森林（禁 NPE）");
    }
}
