package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.model.BookCategory;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * V2 书籍分类多级树纯函数判据（第 187 轮·IA 各域多级分类 book 域）：端点与 ui 共用一份口径。
 */
public final class BookCategoryTree {

    private BookCategoryTree() {
    }

    /** 平面列表 → 森林（孤儿挂 roots 禁丢；children 按列表序）。 */
    public static List<BookCategory> buildTree(List<BookCategory> flat) {
        List<BookCategory> roots = new ArrayList<>();
        if (flat == null || flat.isEmpty()) {
            return roots;
        }
        Map<String, BookCategory> byId = new HashMap<>();
        for (BookCategory c : flat) {
            if (c != null && c.getId() != null) {
                byId.put(c.getId(), c);
            }
        }
        for (BookCategory c : flat) {
            if (c == null || c.getId() == null) {
                continue;
            }
            BookCategory parent = (c.getParentId() == null || c.getParentId().isEmpty())
                ? null : byId.get(c.getParentId());
            if (parent == null) {
                roots.add(c);
            } else {
                parent.getChildren().add(c);
            }
        }
        return roots;
    }

    /** 上溯深度（0=顶级）；带环保护上限 64 步，防脏数据死循环。 */
    public static int depthOf(BookCategory node, Map<String, BookCategory> byId) {
        int depth = 0;
        BookCategory cur = node;
        while (cur != null && cur.getParentId() != null && depth < 64) {
            cur = byId.get(cur.getParentId());
            depth++;
        }
        return depth;
    }
}
