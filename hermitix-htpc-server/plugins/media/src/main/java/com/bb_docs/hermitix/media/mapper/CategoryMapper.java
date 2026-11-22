package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.Category;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 自定义分类（多级树）；SQL 见同包 CategoryMapper.xml（U-3：mapper XML 为主）。 */
public interface CategoryMapper {

    List<Category> findAll();

    Category findById(@Param("id") String id);

    List<Category> findChildren(@Param("parentId") String parentId);

    int insert(Category c);

    int update(Category c);

    int deleteById(@Param("id") String id);
}
