package com.bb_docs.hermitix.storage.fm.mapper;

import com.bb_docs.hermitix.storage.fm.FmRefEntry;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** fm_ref mapper (FM-19 reference registry); XML same package+name (MyBatis auto-load convention). */
public interface FmRefMapper {

    int insert(FmRefEntry entry);

    /** Locator lookup (unique index uk_fm_ref_locator); null when absent. */
    FmRefEntry findByLocator(@Param("bucket") String bucket,
                            @Param("objectKey") String objectKey,
                            @Param("refDomain") String refDomain,
                            @Param("refEntityId") String refEntityId);

    /** Reverse lookup (FM-19): every ref on one object locator, oldest first. */
    List<FmRefEntry> listByKey(@Param("bucket") String bucket,
                              @Param("objectKey") String objectKey);

    /** Forward lookup: every object referenced by one domain entity, oldest first. */
    List<FmRefEntry> listByEntity(@Param("refDomain") String refDomain,
                                 @Param("refEntityId") String refEntityId);

    /** Release one locator ref; returns affected rows (0 = nothing to release). */
    int deleteByLocator(@Param("bucket") String bucket,
                        @Param("objectKey") String objectKey,
                        @Param("refDomain") String refDomain,
                        @Param("refEntityId") String refEntityId);

    /** Active ref count on an object locator (delete-protection hook, FM-19 handoff). */
    long countByKey(@Param("bucket") String bucket,
                    @Param("objectKey") String objectKey);

    /** Cascade release (FM-19 SC-FM-07 confirmed delete): every ref on one object locator. */
    int deleteByKey(@Param("bucket") String bucket,
                    @Param("objectKey") String objectKey);

    /** FM-10/11 ref sync (SC-04 zero staleness on move): re-key every ref on one locator. */
    int updateKey(@Param("bucket") String bucket,
                  @Param("oldKey") String oldKey,
                  @Param("newKey") String newKey);
}
