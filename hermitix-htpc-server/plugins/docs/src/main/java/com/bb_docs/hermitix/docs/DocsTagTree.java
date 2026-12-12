package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.model.DocTag;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * V3 标签多级树纯函数判据（第 184 轮·IA 各域多级分类 docs 域）：端点与 ui 共用一份口径。
 */
public final class DocsTagTree {

    private DocsTagTree() {
    }

    /** 平面列表 → 森林（孤儿挂 roots 禁丢；children 按列表序）。 */
    public static List<DocTag> buildTree(List<DocTag> flat) {
        List<DocTag> roots = new ArrayList<>();
        if (flat == null || flat.isEmpty()) {
            return roots;
        }
        Map<String, DocTag> byId = new HashMap<>();
        for (DocTag t : flat) {
            if (t != null && t.getId() != null) {
                byId.put(t.getId(), t);
            }
        }
        for (DocTag t : flat) {
            if (t == null || t.getId() == null) {
                continue;
            }
            DocTag parent = (t.getParentId() == null || t.getParentId().isEmpty())
                ? null : byId.get(t.getParentId());
            if (parent == null) {
                roots.add(t);
            } else {
                parent.getChildren().add(t);
            }
        }
        return roots;
    }

    /** 上溯深度（0=顶级）；带环保护上限 64 步，防脏数据死循环。 */
    public static int depthOf(DocTag node, Map<String, DocTag> byId) {
        int depth = 0;
        DocTag cur = node;
        while (cur != null && cur.getParentId() != null && depth < 64) {
            cur = byId.get(cur.getParentId());
            depth++;
        }
        return depth;
    }
}
