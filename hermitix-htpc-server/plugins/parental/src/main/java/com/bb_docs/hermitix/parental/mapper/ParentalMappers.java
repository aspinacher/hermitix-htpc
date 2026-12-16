package com.bb_docs.hermitix.parental.mapper;

import java.util.List;

/** parental-plugin mapper 登记清单（LearnMappers.all() 同惯例；插件 start 断言用）。 */
public final class ParentalMappers {

    private ParentalMappers() {
    }

    public static List<Class<?>> all() {
        return List.of(
                FamilyChildMapper.class,
                ParentalPolicyMapper.class,
                ContentRatingMapper.class,
                ParentalUsageDailyMapper.class,
                ParentalAuditMapper.class);
    }
}
