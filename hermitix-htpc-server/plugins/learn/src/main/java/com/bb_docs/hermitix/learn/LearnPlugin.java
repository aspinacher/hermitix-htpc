package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.learn.service.LearnHealthCheck;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;

/**
 * M4 learn-plugin 入口（docs/05 主功能扩展方案）。
 * 启动序列：共享数据层 → mapper 全量断言 → Flyway V1（独立 history 表）→
 * 路由装配（受保护挂 LearnGuard）→ 健康登记。
 */
public final class LearnPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(LearnPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_learn_plugin";

    @Override
    public void start(PluginContext ctx) {
        DataAccess data = ctx.service(DataAccess.class);

        data.registerMappers(LearnMappers.all());
        data.registerMappers(LmsMappers.all());
        data.assertMappersRegistered(LearnMappers.all());
        data.assertMappersRegistered(LmsMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        AuthService auth = ctx.service(AuthService.class);
        com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles = null;
        try {
            storageProfiles = ctx.service(com.bb_docs.hermitix.server.api.spi.StorageProfiles.class);
        } catch (IllegalStateException notYet) {
            // storage-plugin 可能后加载：拿不到不阻断启动，请求期校验自然降级（§P-234）
        }
        // LRN-20（分册1 §6）：ParentalGovernance 硬依赖直取（同 AuthService 先例，不用 try/catch 降级——
        // 其 stale-null 缺陷于提供器后加载）；learn Plugin-Dependencies 声明 parental-plugin，
        // PluginManager 拓扑序保证 parental 先 start；依赖缺失=宿主启动报「插件依赖缺失」（部署级约束）
        com.bb_docs.hermitix.server.api.spi.ParentalGovernance parentalGovernance =
                ctx.service(com.bb_docs.hermitix.server.api.spi.ParentalGovernance.class);
        LearnEndpoints.Ctx mctx = new LearnEndpoints.Ctx(data, auth, storageProfiles, parentalGovernance);
        // 路由顺序纪律（宿主 RouterImpl first-match-wins）：LRN-16/17 新路由（静态段 /api/learn/shared/**、
        // /api/learn/decks/import 及 /decks/{id}/export|share）必须先于 LearnEndpoints 的
        // /api/learn/decks/{id} 动态段族注册；顺序回归测试 = LearnRouteOrderTest（模式同 media MediaPlayerRouteOrderTest）。
        LearnDeckShareEndpoints.register(ctx.router(), mctx);
        LearnDeckTransferEndpoints.register(ctx.router(), mctx);
        // G6 LMS · B2：课程结构组+报名/进度组（/api/learn/{courses,chapters,lessons,resources,enrollments,progress}/**，
        // 与既有路由族零交叠；仍按惯例先于 LearnEndpoints 注册，回归=LearnRouteOrderTest）
        LmsCourseEndpoints.register(ctx.router(), mctx);
        LmsEnrollmentEndpoints.register(ctx.router(), mctx);
        // B-16 LRN-19 终裁簇（2026-12-16）：增量同步 feed（GET /api/learn/changes，静态段与既有路由族零交叠；
        // 仍按惯例先于 LearnEndpoints 注册，回归=LearnRouteOrderTest）
        LmsChangesEndpoints.register(ctx.router(), mctx);
        // G6 LMS · B3：作业组+考试组（含 attempt/answer/grade）+课程成员组
        // （/api/learn/{assignments,submissions,exams,questions,attempts}/** 与 /courses/{id}/members、/course-members/{id}，
        // 与既有路由族零交叠；先于 LearnEndpoints 注册，回归=LearnRouteOrderTest）
        LmsAssignmentEndpoints.register(ctx.router(), mctx);
        LmsExamEndpoints.register(ctx.router(), mctx);
        LmsAttemptEndpoints.register(ctx.router(), mctx);
        LmsMemberEndpoints.register(ctx.router(), mctx);
        // LRN-10 L2：督导聚合端点（/api/learn/supervision 静态段，四口径同源双读差=0；先于 LearnEndpoints 注册，回归=LearnRouteOrderTest）
        LmsSupervisionEndpoints.register(ctx.router(), mctx);
        // LRN-09：成绩簿聚合端点（/api/learn/gradebook 静态段，默认最高口径+留痕+趋势；同源复用督导分组函数；
        // 先于 LearnEndpoints 注册，回归=LearnRouteOrderTest）
        LmsGradebookEndpoints.register(ctx.router(), mctx);
        LearnEndpoints.register(ctx.router(), mctx);

        ctx.registerHealth(new LearnHealthCheck(data));
        LOG.info("learn-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    @Override
    public void stop() {
        LOG.info("learn-plugin stopped");
    }
}
