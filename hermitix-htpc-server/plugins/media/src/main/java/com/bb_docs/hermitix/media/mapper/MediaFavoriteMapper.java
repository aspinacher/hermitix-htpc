package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaFavoriteItem;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** MED-05 收藏；SQL 见同包 MediaFavoriteMapper.xml。 */
public interface MediaFavoriteMapper {

    /** 收藏列表（join media_item 取全字段 + favorite_time；收藏时间降序，id 次级键确定性）。 */
    List<MediaFavoriteItem> listByUser(@Param("userId") String userId);

    long countByUser(@Param("userId") String userId, @Param("itemId") String itemId);

    int insert(@Param("id") String id, @Param("userId") String userId, @Param("itemId") String itemId);

    int delete(@Param("userId") String userId, @Param("itemId") String itemId);

    /** 条目随行删除（防孤儿行；audit-286 I1-2 级联补齐；用户级行按 item 全量清）。 */
    int deleteByItemId(@Param("itemId") String itemId);
}
