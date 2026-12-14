package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.Track;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 曲目；SQL 见同包 TrackMapper.xml（含扫描批量判重/批量写）。 */
public interface TrackMapper {

    Track findById(@Param("id") String id);

    /** SEC-02：端点读口按请求者作用域（非属主=不可见=不存在） */
    Track findByIdVisible(@Param("id") String id, @Param("userId") String userId);

    /** 库扫描批量判重：按 object_key 集合取回已存在行 */
    List<Track> findByKeys(@Param("keys") List<String> keys);

    List<Track> findByAlbum(@Param("albumId") String albumId);

    /** SEC-02：端点读口按请求者作用域 */
    List<Track> findByAlbumVisible(@Param("albumId") String albumId, @Param("userId") String userId);

    List<Track> search(@Param("q") String q, @Param("limit") int limit, @Param("offset") int offset);

    /** SEC-02：端点读口按请求者作用域（scan/内部统计仍用全局 search） */
    List<Track> searchVisible(@Param("userId") String userId, @Param("q") String q, @Param("limit") int limit, @Param("offset") int offset);

    List<Track> listVisibleByNode(@Param("userId") String userId, @Param("nodeId") String nodeId,
                                  @Param("q") String q, @Param("limit") int limit, @Param("offset") int offset);

    long count();

    long countByAlbum(@Param("albumId") String albumId);

    int insert(Track track);

    /** 扫描批量写：单语句多值 INSERT（XML 实现） */
    int insertBatch(@Param("list") List<Track> tracks);

    /** 扫描刷新：对象已存在时补齐缺失元信息（title/album_id），不重复插入 */
    /** 第252轮：删除曲目（审核暴露的缺口；属主校验在端点层用 findByIdVisible）。 */
    int delete(@Param("id") String id);

    int refresh(Track track);
}
