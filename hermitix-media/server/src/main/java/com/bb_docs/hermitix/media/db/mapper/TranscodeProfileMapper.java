package com.bb_docs.hermitix.media.db.mapper;

import com.bb_docs.hermitix.media.model.TranscodeProfile;
import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface TranscodeProfileMapper {

    List<TranscodeProfile> findAll();

    TranscodeProfile findById(@Param("id") String id);

    TranscodeProfile findByName(@Param("name") String name);

    int isBuiltin(@Param("id") String id);

    int insert(TranscodeProfile p);

    int update(TranscodeProfile p);

    int updateBuiltinTuning(@Param("id") String id,
                            @Param("name") String name,
                            @Param("args") String args);

    int deleteById(@Param("id") String id);
}