package com.bb_docs.hermitix.storage.fm.mapper;

import com.bb_docs.hermitix.storage.fm.FmRecycleEntry;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Optional;

/** fm_recycle mapper (FM-14/15); XML same package+name (MyBatis auto-load convention). */
public interface FmRecycleMapper {

    int insert(FmRecycleEntry entry);

    Optional<FmRecycleEntry> findActiveById(String id);

    /** Active rows for a profile+bucket, newest first; optional object-key prefix filter. */
    List<FmRecycleEntry> listActive(@Param("profileId") String profileId,
                                    @Param("bucket") String bucket,
                                    @Param("keyPrefix") String keyPrefix,
                                    @Param("limit") int limit,
                                    @Param("offset") int offset);

    long countActive(@Param("profileId") String profileId,
                     @Param("bucket") String bucket,
                     @Param("keyPrefix") String keyPrefix);

    /** All active rows for a profile+bucket (empty-trash path; unbounded by design). */
    List<FmRecycleEntry> listActiveAll(@Param("profileId") String profileId,
                                       @Param("bucket") String bucket);

    int markRestored(@Param("id") String id,
                     @Param("restoredAt") LocalDateTime restoredAt,
                     @Param("restoredKey") String restoredKey);

    int markPurged(@Param("id") String id,
                   @Param("purgedAt") LocalDateTime purgedAt);

    /** Rows whose retention expired and are not restored/purged yet (delayed purge job). */
    List<FmRecycleEntry> findExpired(@Param("now") LocalDateTime now,
                                     @Param("limit") int limit);
}
