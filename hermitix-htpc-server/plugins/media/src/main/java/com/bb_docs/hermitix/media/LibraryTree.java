package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.model.MediaLibrary;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * V8 媒体库多级树（第 160 轮·IA 各域多级分类 video 域）：纯函数判据，ui 与端点共用一份口径。
 * 库无 update/delete（不可变）→ 无防环/删守卫需求，只需 buildTree 与 childCount。
 */
public final class LibraryTree {

    private LibraryTree() {
    }

    /** 平面列表 → 森林（孤儿挂 roots 禁丢；children 按列表序）。 */
    public static List<MediaLibrary> buildTree(List<MediaLibrary> flat) {
        List<MediaLibrary> roots = new ArrayList<>();
        if (flat == null || flat.isEmpty()) {
            return roots;
        }
        Map<String, MediaLibrary> byId = new HashMap<>();
        for (MediaLibrary l : flat) {
            if (l != null && l.getId() != null) {
                byId.put(l.getId(), l);
            }
        }
        for (MediaLibrary l : flat) {
            if (l == null || l.getId() == null) {
                continue;
            }
            MediaLibrary parent = (l.getParentId() == null || l.getParentId().isEmpty())
                ? null : byId.get(l.getParentId());
            if (parent == null) {
                roots.add(l);
            } else {
                parent.getChildren().add(l);
            }
        }
        return roots;
    }

    /** 直接子库数量。 */
    public static int childCount(List<MediaLibrary> flat, String parentId) {
        if (flat == null || parentId == null) {
            return 0;
        }
        int cnt = 0;
        for (MediaLibrary l : flat) {
            if (l != null && parentId.equals(l.getParentId())) {
                cnt++;
            }
        }
        return cnt;
    }
}
