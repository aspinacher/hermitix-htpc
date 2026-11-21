package com.bb_docs.hermitix.vision.mapper;

import com.bb_docs.hermitix.vision.model.Annotation;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 文字批注（VI-6）；SQL 见同包 AnnotationMapper.xml。 */
public interface AnnotationMapper {

    int insert(Annotation annotation);

    Annotation findById(@Param("id") String id);

    /** 修改正文并刷新 updated_at */
    int updateBody(@Param("id") String id, @Param("body") String body);

    int delete(@Param("id") String id);

    List<Annotation> listByPhoto(@Param("photoId") String photoId);
}
