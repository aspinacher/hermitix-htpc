package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.MetadataCacheRow;
import org.apache.ibatis.annotations.Param;

/** metadata_cache mapper（外部数据缓存：DB 有界 + TTL，修 L-16）。 */
public interface MetadataCacheMapper {

    MetadataCacheRow selectValid(@Param("cacheKey") String cacheKey, @Param("now") java.time.Instant now);

    int insert(MetadataCacheRow row);

    int update(MetadataCacheRow row);
}
