package com.bb_docs.hermitix.docs.mapper;

import java.util.List;

/** docs-plugin 全部 mapper（M-2 惯例：启动期全量注册并断言）。 */
public final class DocsMappers {

    public static final List<Class<?>> ALL = List.of(DocMapper.class, TagMapper.class, BlockDocMapper.class,
            DocTagMapper.class, DocAnnotationMapper.class, DocTrashMapper.class);

    private DocsMappers() {
    }

    public static List<Class<?>> all() {
        return ALL;
    }
}
