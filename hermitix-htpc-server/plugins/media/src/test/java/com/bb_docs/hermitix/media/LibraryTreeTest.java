package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.model.MediaLibrary;

import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/**
 * V8 媒体库多级树纯函数判据（LibraryTree）：正反例全覆盖。
 * 库无 update/delete（不可变）→ 无防环/删守卫，只验 buildTree 与 childCount。
 */
class LibraryTreeTest {

    private static MediaLibrary lib(String id, String parentId, String name) {
        MediaLibrary l = new MediaLibrary();
        l.setId(id);
        l.setParentId(parentId);
        l.setName(name);
        return l;
    }

    @Test
    void buildsNestedTree() {
        List<MediaLibrary> roots = LibraryTree.buildTree(List.of(
            lib("root", null, "电影库"), lib("sub1", "root", "动作片"), lib("sub2", "root", "科幻片"),
            lib("root2", null, "剧集库")));
        assertEquals(2, roots.size(), "两个根库");
        MediaLibrary root = roots.stream().filter(l -> l.getId().equals("root")).findFirst().orElseThrow();
        assertEquals(2, root.getChildren().size(), "root 下两个子库");
        assertEquals("动作片", root.getChildren().get(0).getName());
    }

    @Test
    void orphanGoesToRoots() {
        // parent 指向不存在（脏数据）→ 挂 roots 禁丢
        List<MediaLibrary> roots = LibraryTree.buildTree(List.of(lib("x", "ghost", "孤儿库")));
        assertEquals(1, roots.size(), "孤儿必须仍可见");
        assertEquals("x", roots.get(0).getId());
    }

    @Test
    void threeLevelsAndEmptyAndNull() {
        List<MediaLibrary> roots = LibraryTree.buildTree(List.of(
            lib("a", null, "A"), lib("b", "a", "B"), lib("c", "b", "C")));
        assertEquals(1, roots.size());
        assertEquals("c", roots.get(0).getChildren().get(0).getChildren().get(0).getId(), "三级链完整");
        assertTrue(LibraryTree.buildTree(List.of()).isEmpty(), "空列表→空森林");
        assertTrue(LibraryTree.buildTree(null).isEmpty(), "null→空森林（禁 NPE）");
    }

    @Test
    void childCountCountsDirectOnly() {
        List<MediaLibrary> flat = List.of(
            lib("p", null, "P"), lib("k1", "p", "K1"), lib("k2", "p", "K2"),
            lib("g", "k1", "G"), lib("x", null, "X"));
        assertEquals(2, LibraryTree.childCount(flat, "p"), "只数直接子节点（孙节点不算）");
        assertEquals(1, LibraryTree.childCount(flat, "k1"), "k1 下一个");
        assertEquals(0, LibraryTree.childCount(flat, null), "parent 空 → 0");
        assertEquals(0, LibraryTree.childCount(null, "p"), "flat 空 → 0");
    }
}
