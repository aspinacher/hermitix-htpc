package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/**
 * MED-05 收藏投影：media_item 全字段 + 收藏时间（收藏列表 join 查询用）。
 * <p>字段映射复用 MediaItemMapper.MediaItemResult（跨命名空间 extends），见 MediaFavoriteMapper.xml。
 */
public class MediaFavoriteItem extends MediaItem {

    private LocalDateTime favoriteTime;

    public LocalDateTime getFavoriteTime() { return favoriteTime; }
    public void setFavoriteTime(LocalDateTime favoriteTime) { this.favoriteTime = favoriteTime; }
}