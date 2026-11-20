package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.ReviewLog;
import org.apache.ibatis.annotations.Param;

import java.util.List;
import java.util.Map;

/** 复习记录；SQL 见同包 ReviewLogMapper.xml。 */
public interface ReviewLogMapper {

    int insert(ReviewLog log);

    /** 每日统计：近 N 天（复习数/正确数，正确=grade>=2） */
    List<Map<String, Object>> dailyStats(@Param("userId") String userId, @Param("days") int days);
}
