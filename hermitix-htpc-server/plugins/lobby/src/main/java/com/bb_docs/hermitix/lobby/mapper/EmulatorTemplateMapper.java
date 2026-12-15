package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.EmulatorTemplateFullRow;
import com.bb_docs.hermitix.lobby.model.EmulatorTemplateRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** emulator_profile_templates mapper（global scope 注册表；os/arch 过滤下推 SQL，修 L-19）。 */
public interface EmulatorTemplateMapper {

    List<EmulatorTemplateRow> selectFiltered(@Param("os") String os, @Param("arch") String arch);

    // 返回 long：与 XML resultType="long" 对齐——声明 int 会让 MyBatis 自身 JDK 代理在返回值转型时
    // 抛 ClassCastException(Long→Integer)，且该异常发生在 method.invoke 内部，外层代理无法适配
    long countAll();

    /** 全列行（A3 from-template 复制源 / A4 dry-run 的 exe_hints 默认 core）。 */
    EmulatorTemplateFullRow selectFullById(@Param("id") String id);
}
