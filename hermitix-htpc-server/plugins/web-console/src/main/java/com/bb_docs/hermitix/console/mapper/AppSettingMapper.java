package com.bb_docs.hermitix.console.mapper;

import org.apache.ibatis.annotations.Param;

/**
 * app_settings 键值表 mapper（web-console 插件；namespace 同名 XML，随 jar 内 resources 分发）。
 * 单行 upsert 语义由 AppTitleService 服务层组合（findByKey→insert/update），
 * SQL 保持方言无关（生产 MySQL / 测试 H2 MODE=MySQL 同跑）。
 */
public interface AppSettingMapper {

    String findByKey(@Param("settingKey") String settingKey);

    int insert(@Param("settingKey") String settingKey, @Param("settingValue") String settingValue,
            @Param("updatedBy") String updatedBy);

    int update(@Param("settingKey") String settingKey, @Param("settingValue") String settingValue,
            @Param("updatedBy") String updatedBy);
}
