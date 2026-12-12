package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.model.Category;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * V7 多级分类树：纯函数判据（ui 与服务端共用同一份口径的模式在本插件内落地——
 * hermitix-server 无跨插件共享 core，故纯函数放插件内并可单测）。
 *
 * 三个判据：
 * 1. buildTree：平面列表（含 parent_id）→ 树（roots + children），
 *    孤儿（parent 指向不存在/非同库）挂到 roots 禁丢弃（数据安全）；
 * 2. isDescendantOrSelf：防环——newParent 命中 self 子树（含自身）时禁用（禁成环）；
 * 3. childCount：删除前提示用（有子节点禁删，防孤儿）。
 */
public final class CategoryTree {

    private CategoryTree() {
    }

    /** 平面列表 → 森林（roots 为先、children 按插入序；孤儿挂 roots 禁丢弃）。 */
    public static List<Category> buildTree(List<Category> flat) {
        List<Category> roots = new ArrayList<>();
        if (flat == null || flat.isEmpty()) {
            return roots;
        }
        Map<String, Category> byId = new HashMap<>();
        for (Category c : flat) {
            if (c != null && c.getId() != null) {
                byId.put(c.getId(), c);
            }
        }
        for (Category c : flat) {
            if (c == null || c.getId() == null) {
                continue;
            }
            String pid = c.getParentId();
            Category parent = (pid == null || pid.isEmpty()) ? null : byId.get(pid);
            if (parent == null) {
                roots.add(c); // 根或孤儿（parent 不在本集合 → 挂 roots，禁丢弃）
            } else {
                parent.getChildren().add(c);
            }
        }
        return roots;
    }

    /**
     * 防环：target 是否为 selfId 自身或其子孙（candidate 沿 parent 链上溯命中 selfId 即子孙）。
     * ancestorChainOfCandidate = candidate 的祖先链（不含 candidate 自身）。
     */
    public static boolean isDescendantOrSelf(String candidateId, String selfId,
                                             List<Category> ancestorChainOfCandidate) {
        if (candidateId == null || selfId == null) {
            return false;
        }
        if (candidateId.equals(selfId)) {
            return true;
        }
        if (ancestorChainOfCandidate == null) {
            return false;
        }
        for (Category a : ancestorChainOfCandidate) {
            if (selfId.equals(a.getId())) {
                return true;
            }
        }
        return false;
    }

    /** 直接子节点数量（flat 全集内计数，供删除前拒删提示）。 */
    public static int childCount(List<Category> flat, String parentId) {
        if (flat == null || parentId == null) {
            return 0;
        }
        int n = 0;
        for (Category c : flat) {
            if (c != null && parentId.equals(c.getParentId())) {
                n++;
            }
        }
        return n;
    }
}
