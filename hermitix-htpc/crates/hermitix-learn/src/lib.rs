//! hermitix-learn（骨架阶段，零依赖；内容归后续各开发代理，R1/R2 依赖白名单由 xtask conflicts 把关）。
//!
//! 学习域（LMS 化，2026-11-26 四终裁）：课程/章节/课时/作业/考试全建模；客户端权威
//! SM-2 排课+LWW 同步，2026-11-26 14:26 产品级存储裁决修订为「learn.db=本地缓存
//! 镜像、SM-2=服务端 recompute 终态权威、离线缓存排课+重连 LWW 收敛」。
//! 契约基线（S1.5 已归档=docs/需求文档/领域细分/学习领域/契约盘点.md）：服务端 learn
//! 插件 11 路由（LearnEndpoints.java:42-56，SM-2 四档，三表 MySQL-only）；缺口=卡片
//! 媒体/共享/分页/limit50 硬编码/days7 硬编码（走 04 §1.5 降级矩阵）。
//! 设计稿=docs/需求文档/领域细分/学习领域/（功能点与场景设计 v1.1 + 领域模型与契约缺口）。
//!
//! db（M5-a）：learn.db 本地缓存层绿地落地（03 卷 §4.6 迁移 0010，照 vision M4-a 同款范式）。
//! 19 张业务表 + sync_outbox + schema_version=21 表；LMS 13 表只拉不写（T-LEARN-05）、
//! v1 可写面=记忆卡族 + review 链；全仓储泛型 sqlx::Executor 兑现 P1 同库同事务。
//! db 层不调网络（契约基线仅约束仓储形态承接）；client/业务层归后续里程碑。
//!
//! client（M5-b）：learn 域客户端门面绿地落地（照 vision M4-b 同款范式）。LearnError
//! 九变体 + net_to_learn 全映射 + 五动词门面（get/get_query/post_json/put_json/
//! delete_req；learn 契约零裸字节/零上传/零 presign 消费点，禁实现 post_raw/
//! stream_get/put_presigned）+ auth（login/pair 三态，复用全域 /api/auth/*）+ discovery
//! （候选薄化层）。契约=docs/需求文档/领域细分/学习领域/契约盘点.md（11 路由全 Host
//! 信封全 Bearer；D-LEARN-01~04 差异见盘点 §4）。
//!
//! business（M5-c，记忆卡最小闭环六模块，G6 裁剪=不挂 LMS Must 制造假进度）：
//! sm2（Sm2.java 1:1 金样纯函数）/ decks（LRN-11）/ cards（LRN-12）/ review
//! （LRN-13/14 调度+会话+outbox drain）/ stats（LRN-15 任意区间聚合）/ mirror
//! （LRN-19/08 全量拉取+LWW 合并）。权威位=离线缓存排期+服务端终态权威（v1.1 终签）。

pub const CRATE_NAME: &str = "hermitix-learn";

/// 池类型重导出（各域 crate 同款口径：app 组装层 OnceCell 持有，零 sqlx 直依）。
pub use sqlx::SqlitePool;

pub mod db;

pub mod client;

pub mod cards;
pub mod decks;
pub mod mirror;
pub mod review;
pub mod sm2;
pub mod stats;
