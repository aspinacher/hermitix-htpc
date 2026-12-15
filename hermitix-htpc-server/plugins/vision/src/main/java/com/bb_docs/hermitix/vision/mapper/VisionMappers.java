package com.bb_docs.hermitix.vision.mapper;

import java.util.List;

/** vision-plugin 全部 mapper（M-2 惯例：启动期全量注册并断言）。 */
public final class VisionMappers {

    public static final List<Class<?>> ALL = List.of(PhotoMapper.class, AlbumMapper.class, CategoryMapper.class, AnnotationMapper.class, GalleryMapper.class, TagMapper.class, PhotoTrashMapper.class);

    private VisionMappers() {
    }

    public static List<Class<?>> all() {
        return ALL;
    }
}
