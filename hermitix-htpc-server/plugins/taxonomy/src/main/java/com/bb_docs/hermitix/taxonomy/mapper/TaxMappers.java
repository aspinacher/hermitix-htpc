package com.bb_docs.hermitix.taxonomy.mapper;

import java.util.List;

public final class TaxMappers {

    private TaxMappers() {
    }

    public static List<Class<?>> all() {
        return List.of(TaxMapper.class);
    }
}
