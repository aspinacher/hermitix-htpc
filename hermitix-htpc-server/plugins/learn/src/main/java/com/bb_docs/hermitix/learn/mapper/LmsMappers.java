package com.bb_docs.hermitix.learn.mapper;

import java.util.List;

/** LMS 数据层全部 mapper（G6 B1；对齐 LearnMappers 的 M-2 惯例：启动期全量注册并断言）。
 * <p>B1 只建表+mapper：V5 迁移经 classpath 扫描自动应用；本清单接入 LearnPlugin.start 随 B2 端点批一并接线。</p> */
public final class LmsMappers {

    public static final List<Class<?>> ALL = List.of(CourseMapper.class, ChapterMapper.class,
            LessonMapper.class, LessonResourceMapper.class, EnrollmentMapper.class,
            LessonProgressMapper.class, CourseMemberMapper.class, AssignmentMapper.class,
            SubmissionMapper.class, ExamMapper.class, QuestionMapper.class,
            AttemptMapper.class, AnswerMapper.class);

    private LmsMappers() {
    }

    public static List<Class<?>> all() {
        return ALL;
    }
}
