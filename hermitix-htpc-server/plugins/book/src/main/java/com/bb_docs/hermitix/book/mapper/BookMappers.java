package com.bb_docs.hermitix.book.mapper;

import java.util.List;

/** book-plugin 全部 mapper（M-2 惯例：启动期全量注册并断言）。 */
public final class BookMappers {

    public static final List<Class<?>> ALL = List.of(BookMapper.class, ProgressMapper.class,
            BookCategoryMapper.class, BookBookmarkMapper.class, BookNoteMapper.class,
            BookStatusMapper.class);

    private BookMappers() {
    }

    public static List<Class<?>> all() {
        return ALL;
    }
}