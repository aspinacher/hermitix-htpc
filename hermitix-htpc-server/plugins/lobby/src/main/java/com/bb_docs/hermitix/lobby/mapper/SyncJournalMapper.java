package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.JournalEntry;
import com.bb_docs.hermitix.lobby.model.JournalRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/**
 * sync_journal mapper（L-4 修复：user_id 租户列）。
 * 历史语义：user_id=0 为全局目录事件（所有租户 pull 可见），>0 为租户私有事件；
 * 存量库（旧 hermit 库）迁入时须按 devices/sessions→users 回填 user_id，回填不了的只能置 0（放大可见性，须人工核对）。
 * pull 过滤：user_id = #{userId} OR user_id = 0（租户隔离回归测试保障 A 用户拉不到 B 用户私有事件）。
 */
public interface SyncJournalMapper {

    int append(JournalEntry entry);

    List<JournalRow> selectChanges(@Param("userId") long userId,
                                   @Param("afterCursor") long afterCursor,
                                   @Param("limit") int limit);

    /** 全量快照游标：所有实体域与全局目录事件的最大 journal id；无事件时为 0。 */
    long selectLatestCursor(@Param("userId") long userId);

    List<JournalRow> selectSnapshotGames(@Param("userId") long userId, @Param("limit") int limit);

    List<JournalRow> selectSnapshotFavorites(@Param("userId") long userId, @Param("limit") int limit);

    List<JournalRow> selectSnapshotTags(@Param("userId") long userId, @Param("limit") int limit);

    List<JournalRow> selectSnapshotGameTags(@Param("userId") long userId, @Param("limit") int limit);

    List<JournalRow> selectSnapshotEmulatorProfiles(@Param("userId") long userId, @Param("limit") int limit);
}
