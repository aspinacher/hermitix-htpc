package com.bb_docs.hermitix.learn.mapper;

import java.util.List;

/** learn-plugin 全部 mapper（M-2 惯例：启动期全量注册并断言）。 */
public final class LearnMappers {

    public static final List<Class<?>> ALL = List.of(DeckMapper.class, CardMapper.class, ReviewLogMapper.class,
            DeckShareMapper.class);

    private LearnMappers() {
    }

    public static List<Class<?>> all() {
        return ALL;
    }
}
