package com.bb_docs.hermitix.lobby.mapper;

import org.apache.ibatis.annotations.Param;

/** app_settings k/v mapper（upsert 由 Java 侧编排：先查后写，方言中立）。 */
public interface SettingsMapper {

    String selectValue(@Param("settingsKey") String settingsKey);

    int insert(@Param("settingsKey") String settingsKey, @Param("settingsValue") String settingsValue);

    int updateValue(@Param("settingsKey") String settingsKey, @Param("settingsValue") String settingsValue);
}
