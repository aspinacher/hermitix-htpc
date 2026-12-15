package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.CourseMember;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;

/** G6 LMS · B3 课程成员组端点（分册1 §3.2 课程成员组 2 路径族/§6 B3 批次含成员组；卷4 L5.1）：
 * 成员邀请/角色状态变更/移除——owner 全权（G16：非属主 404）。
 *
 * <p>语义（分册1 §3.2/§3.3；LRN-18 指派=加成员行）：role=teacher|student（owner 为课程隐式角色，
 * 不经成员路由指派——邀请 owner 409）；private 课程不开放邀请（409，分册1 §3.2 口径；卷4b「仅限被邀请者」
 * 为草案层，以终稿为准，批次回报披露）；uk(course_id,user_id) 幂等——重复邀请=更新角色并复活为 active
 * （removed/软删行同复活，对齐 B2 enroll 复活语义）；成员=可见性层，与报名分层（§1.2 边界4 禁混）。</p>
 *
 * <p>纪律（B3 任务书）：信封 json() 只写 data；G16 归属 404；PUT rev 从宽（optionalRev，工作流写入惯例）；
 * camelCase；时间 RFC3339（G12）。路由顺序纪律：/api/learn/courses/{id}/members 与 B2 的 /courses/{id} 动态段
 * 段数不同（RoutePath 锚定匹配）零碰撞；/course-members/{id} 全新段（回归=LearnRouteOrderTest）。</p> */
final class LmsMemberEndpoints {

    private LmsMemberEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        router.get("/api/learn/courses/{id}/members", guard, e -> listMembers(e, c));
        router.post("/api/learn/courses/{id}/members", guard, e -> inviteMember(e, c));
        router.put("/api/learn/course-members/{id}", guard, e -> updateMember(e, c));
        router.delete("/api/learn/course-members/{id}", guard, e -> removeMember(e, c));
    }

    /** 成员列表（owner 全权；非属主 404）：含 invited/active/removed 全状态行（管理视角）。 */
    private static void listMembers(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String courseId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(courseId, "course id");
        LmsSupport.requireOwnedCourse(c, userId, courseId);
        LmsSupport.Page page = LmsSupport.parsePage(e);
        e.response().json(200, LmsSupport.pageOf(aliveMembers(c.data().mapper(CourseMemberMapper.class).listByCourseId(courseId))
                .stream().map(LmsMemberEndpoints::memberView).toList(), page));
    }

    /** 邀请/指派（owner）：{userId, role: teacher|student}；private 课程不开放（409）；邀请 owner 409；
     * uk 幂等——已有行（含 removed/软删）更新角色并复活 active（LRN-18 指派语义）。 */
    private static void inviteMember(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String courseId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(courseId, "course id");
        Course course = LmsSupport.requireOwnedCourse(c, userId, courseId);
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String targetUserId = body.path("userId").asText(null);
        LearnHttpSupport.requireNonBlank(targetUserId, "userId");
        String role = LmsSupport.requireEnum(body, "role", LmsSupport.MEMBER_ROLE);
        targetUserId = targetUserId.trim();
        if (targetUserId.equals(course.getOwnerUserId())) {
            throw new ApiException(ErrorCode.CONFLICT, "课程属主无需邀请为成员");
        }
        if ("private".equals(course.getVisibility())) {
            throw new ApiException(ErrorCode.CONFLICT, "private 课程不开放成员邀请");
        }
        CourseMemberMapper members = c.data().mapper(CourseMemberMapper.class);
        CourseMember existing = members.findByCourseAndUser(courseId, targetUserId);
        LocalDateTime now = LocalDateTime.now();
        CourseMember member = new CourseMember();
        member.setId(existing != null ? existing.getId() : UUID.randomUUID().toString());
        member.setCourseId(courseId);
        member.setUserId(targetUserId);
        member.setRole(role);
        member.setStatus("active");
        member.setUpdatedAt(now);
        member.setRev(existing != null ? existing.getRev() + 1 : 0);
        member.setDeletedAt(null);
        if (existing == null || existing.getDeletedAt() == null) {
            members.upsert(member);
        } else {
            // 复活软删行：upsert 的 ON DUPLICATE 子句不写 deleted_at，改走全量 update（B2 enroll 同型）
            members.update(member);
        }
        CourseMember saved = members.findByCourseAndUser(courseId, targetUserId);
        e.response().json(200, memberView(saved != null ? saved : member));
    }

    /** 角色/状态变更（owner）：{role?, status?} 至少其一语义（缺失不动）；rev 从宽。 */
    private static void updateMember(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "course member id");
        CourseMember member = requireMember(c, id);
        Course course = LmsSupport.requireOwnedCourse(c, userId, member.getCourseId());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        int newRev = LmsSupport.optionalRev(body, member.getRev());
        if (body.has("role")) {
            String role = LmsSupport.requireEnum(body, "role", LmsSupport.MEMBER_ROLE);
            if (member.getUserId().equals(course.getOwnerUserId())) {
                throw new ApiException(ErrorCode.CONFLICT, "课程属主角色不可经成员路由变更");
            }
            member.setRole(role);
        }
        if (body.has("status")) {
            member.setStatus(LmsSupport.requireEnum(body, "status", LmsSupport.MEMBER_STATUS));
        }
        member.setRev(newRev);
        member.setUpdatedAt(LocalDateTime.now());
        c.data().mapper(CourseMemberMapper.class).update(member);
        e.response().json(200, memberView(member));
    }

    /** 移除（owner）：软删（deleted_at）——课程从孩子列表消失、历史进度保留（LRN-18 验收口径）；
     * 属主行不可移除（409，防御性——正常属主无成员行）。 */
    private static void removeMember(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "course member id");
        CourseMember member = requireMember(c, id);
        Course course = LmsSupport.requireOwnedCourse(c, userId, member.getCourseId());
        if (member.getUserId().equals(course.getOwnerUserId())) {
            throw new ApiException(ErrorCode.CONFLICT, "课程属主不可移除");
        }
        LocalDateTime now = LocalDateTime.now();
        member.setDeletedAt(now);
        member.setRev(member.getRev() + 1);
        member.setUpdatedAt(now);
        c.data().mapper(CourseMemberMapper.class).update(member);
        e.response().noContent();
    }

    private static CourseMember requireMember(LearnEndpoints.Ctx c, String id) {
        CourseMember member = c.data().mapper(CourseMemberMapper.class).findById(id);
        if (member == null || member.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课程成员不存在: " + id);
        }
        return member;
    }

    private static java.util.List<CourseMember> aliveMembers(java.util.List<CourseMember> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    // ---------- 实体视图 ----------

    static Map<String, Object> memberView(CourseMember member) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", member.getId());
        out.put("courseId", member.getCourseId());
        out.put("userId", member.getUserId());
        out.put("role", member.getRole());
        out.put("status", member.getStatus());
        out.put("updatedAt", LmsSupport.rfc3339(member.getUpdatedAt()));
        out.put("rev", member.getRev());
        return out;
    }
}
