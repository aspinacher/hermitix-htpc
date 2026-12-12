package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.model.Category;

import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/**
 * V7 多级分类树纯函数判据（CategoryTree）：正反例全覆盖。
 * buildTree=平面→森林（孤儿挂 roots 禁丢）· isDescendantOrSelf=防环 · childCount=删前拒删。
 */
class VisionCategoryTreeTest {

    private static Category cat(String id, String parentId) {
        Category c = new Category();
        c.setId(id);
        c.setName("cat-" + id);
        c.setParentId(parentId);
        return c;
    }

    @Test
    void buildsTwoLevelTree() {
        List<Category> roots = CategoryTree.buildTree(List.of(
            cat("a", null), cat("a1", "a"), cat("b", null)));
        assertEquals(2, roots.size(), "两个根分类");
        Category a = roots.stream().filter(c -> c.getId().equals("a")).findFirst().orElseThrow();
        assertEquals(1, a.getChildren().size(), "a 下挂一个子节点");
        assertEquals("a1", a.getChildren().get(0).getId());
    }

    @Test
    void orphanGoesToRootsNotDropped() {
        // parent 指向不在集合内的 id（脏数据/跨库）→ 挂 roots，禁丢弃（数据安全）
        List<Category> roots = CategoryTree.buildTree(List.of(cat("x", "ghost")));
        assertEquals(1, roots.size(), "孤儿必须仍可见");
        assertEquals("x", roots.get(0).getId());
    }

    @Test
    void threeLevelsAndEmpty() {
        List<Category> roots = CategoryTree.buildTree(List.of(
            cat("r", null), cat("m", "r"), cat("l", "m")));
        assertEquals(1, roots.size());
        assertEquals("l", roots.get(0).getChildren().get(0).getChildren().get(0).getId(),
            "三级链条完整");
        assertTrue(CategoryTree.buildTree(List.of()).isEmpty(), "空列表→空森林");
        assertTrue(CategoryTree.buildTree(null).isEmpty(), "null→空森林（禁 NPE）");
    }

    @Test
    void cycleGuardCoversSelfAndDescendants() {
        // 候选父的祖先链若命中 selfId → 禁（会把 self 变成自己的子孙）
        List<Category> chainOfCandidate = List.of(cat("m", "r"), cat("r", null));
        assertTrue(CategoryTree.isDescendantOrSelf("a", "a", chainOfCandidate),
            "候选父 = 自身 → 禁");
        assertTrue(CategoryTree.isDescendantOrSelf("m", "r", chainOfCandidate),
            "候选父的祖先含 self → 禁（r 是 m 的父）");
        assertFalse(CategoryTree.isDescendantOrSelf("r", "z", chainOfCandidate),
            "候选父与 self 无祖孙关系 → 放行");
        assertFalse(CategoryTree.isDescendantOrSelf(null, "a", chainOfCandidate),
            "候选父空 → 不禁（由端点层判 404）");
    }

    @Test
    void childCountGuardsDelete() {
        List<Category> flat = List.of(cat("p", null), cat("k1", "p"), cat("k2", "p"), cat("x", null));
        assertEquals(2, CategoryTree.childCount(flat, "p"), "直接子节点计数");
        assertEquals(0, CategoryTree.childCount(flat, null), "parent 空 → 0");
        assertEquals(0, CategoryTree.childCount(null, "p"), "flat 空 → 0");
    }
}
