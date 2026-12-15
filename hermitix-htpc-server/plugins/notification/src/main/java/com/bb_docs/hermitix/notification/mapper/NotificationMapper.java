package com.bb_docs.hermitix.notification.mapper;

import com.bb_docs.hermitix.notification.model.Notification;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;

/** notification 表读写（resultType + 列别名，记录型模型无 setter；形态对齐 AuditEventMapper）。 */
public interface NotificationMapper {

    /** 插入（自增 id 回填）。 */
    int insert(Notification notification);

    /** 单条（id+user_id 双条件——跨用户不可见=不存在口径）。 */
    Notification findById(@Param("id") long id, @Param("userId") String userId);

    /** 分页列表（unreadOnly=true 仅未读；occurred_at 倒序）。 */
    List<Notification> selectPage(@Param("userId") String userId, @Param("unreadOnly") boolean unreadOnly,
                                  @Param("offset") long offset, @Param("limit") int limit);

    /** 全量计数（列表 total）。 */
    long countAll(@Param("userId") String userId);

    /** 未读计数（徽标轮询轻量端点 + 列表 unreadCount）。 */
    long countUnread(@Param("userId") String userId);

    /** 全表计数（健康探针指标）。 */
    long countTotal();

    /** 降噪聚合候选：同 user+dedup_key 且 occurred_at >= windowStart 的最新一行（§5.3.1）。 */
    Notification findDedupCandidate(@Param("userId") String userId, @Param("dedupKey") String dedupKey,
                                    @Param("windowStart") LocalDateTime windowStart);

    /** 聚合更新：title/body/payload 重渲染 + occurred_at/expires_at 刷新 + 复活为未读（read_at 清空）。 */
    int updateAggregated(@Param("id") long id, @Param("title") String title, @Param("body") String body,
                         @Param("payloadJson") String payloadJson, @Param("occurredAt") LocalDateTime occurredAt,
                         @Param("expiresAt") LocalDateTime expiresAt);

    /** 已读（幂等：仅未读行生效；返回 0/1）。 */
    int markRead(@Param("id") long id, @Param("userId") String userId, @Param("readAt") LocalDateTime readAt);

    /** 全部已读（仅未读行；返回更新数）。 */
    int markAllRead(@Param("userId") String userId, @Param("readAt") LocalDateTime readAt);

    /** 删除单条（id+user_id 双条件）。 */
    int deleteById(@Param("id") long id, @Param("userId") String userId);

    /** 清空本人全部通知。 */
    int deleteAll(@Param("userId") String userId);

    /** 保留期到期行（expires_at <= now，有界批量）。 */
    List<Notification> selectExpired(@Param("now") LocalDateTime now, @Param("limit") int limit);

    /** 按主键删除（保留期清理用）。 */
    int deleteRow(@Param("id") long id);

    /** 用户行数（每用户上限检查）。 */
    long countByUser(@Param("userId") String userId);

    /** 上限清理第一步：删最旧已读（occurred_at 正序）。 */
    int deleteOldestRead(@Param("userId") String userId, @Param("limit") int limit);

    /** 上限清理第二步：已读不够再删最旧未读。 */
    int deleteOldestUnread(@Param("userId") String userId, @Param("limit") int limit);
}
