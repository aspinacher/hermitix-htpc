package com.bb_docs.hermitix.media.db.mapper;

import com.bb_docs.hermitix.media.model.Category;
import org.apache.ibatis.annotations.Delete;
import org.apache.ibatis.annotations.Insert;
import org.apache.ibatis.annotations.Param;
import org.apache.ibatis.annotations.Select;

import java.util.List;

public interface CategoryMapper {

    @Select("SELECT * FROM category ORDER BY sort ASC, id ASC")
    List<Category> findAll();

    @Select("SELECT * FROM category WHERE id = #{id}")
    Category findById(@Param("id") String id);

    @Select("SELECT * FROM category WHERE parent_id = #{parentId} ORDER BY sort ASC")
    List<Category> findChildren(@Param("parentId") String parentId);

    @Insert("INSERT INTO category (id, parent_id, name, icon, sort) "
            + "VALUES (#{id}, #{parentId}, #{name}, #{icon}, #{sort})")
    int insert(Category c);

    @Delete("DELETE FROM category WHERE id = #{id}")
    int deleteById(@Param("id") String id);
}