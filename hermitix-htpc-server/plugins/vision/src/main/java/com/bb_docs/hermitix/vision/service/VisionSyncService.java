package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.model.Photo;

import java.util.List;

/**
 * 物理联动同步（v2.1，docs/04 §4）：分类改名/照片移动时的对象迁移 + DB key 回写。
 * 窄接口缝（测试用内存替身）；生产由 VisionStorage::move 提供。缩略图对象随宿主同步迁移。
 */
public final class VisionSyncService {

    /** 对象迁移缝：copy+delete（幂等） */
    public interface ObjectMover {
        void move(String fromKey, String toKey);
    }

    /**
     * 第294轮·绑定路由：按行解析迁移缝（行内 storage_profile_id → 对应存储）。
     * 目录级迁移的行可分属不同 profile（相册改绑史），逐行解析避免跨存储错迁。
     */
    public interface MoverResolver {
        ObjectMover moverFor(Photo p);
    }

    private VisionSyncService() {
    }

    /** 单照片迁移：原图 + 缩略图 + DB key 回写。newKey 与旧 key 相同时幂等跳过。 */
    public static void movePhoto(Photo p, String newKey, ObjectMover mover, PhotoMapper photos) {
        if (p.getObjectKey().equals(newKey)) {
            return;
        }
        mover.move(p.getObjectKey(), newKey);
        String newThumb = null;
        if (p.getThumbKey() != null && !p.getThumbKey().isBlank()) {
            newThumb = newKey + ".thumb.jpg";
            mover.move(p.getThumbKey(), newThumb);
        }
        photos.updateKey(p.getId(), newKey, newThumb);
        p.setObjectKey(newKey);
        p.setThumbKey(newThumb);
    }

    /** 分类目录改名：旧前缀下全部照片迁移到新前缀；返回迁移张数。 */
    public static int moveCategoryPhotos(List<Photo> rows, String oldPrefix, String newPrefix,
                                         ObjectMover mover, PhotoMapper photos) {
        return moveCategoryPhotos(rows, oldPrefix, newPrefix, p -> mover, photos);
    }

    /** 第294轮·绑定路由版本：逐行按行内 profile 解析迁移缝。 */
    public static int moveCategoryPhotos(List<Photo> rows, String oldPrefix, String newPrefix,
                                         MoverResolver resolver, PhotoMapper photos) {
        int moved = 0;
        for (Photo p : rows) {
            String suffix = p.getObjectKey().substring(oldPrefix.length());
            movePhoto(p, newPrefix + suffix, resolver.moverFor(p), photos);
            moved++;
        }
        return moved;
    }
}
