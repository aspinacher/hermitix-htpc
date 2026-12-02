//! hermitix-book（M7 启动：book 域 = 书籍；内容归 M7-a/b/c 各开发批，R1/R2 依赖白名单
//! 由 xtask conflicts 把关）。
//!
//! 书籍域（S1.5 B10 契约盘点 6 路由 = 上传入库 1 / 书架检索 2 / 阅读直链 1 / 进度读写 2；
//! Host 信封全 Bearer；planned 12 端点族=书签笔记/想读/书籍维护，服务端先行）：
//! 服务端 book-plugin + S3 = 唯一事实来源，book.db 全表 = 缓存镜像 / 本地优先
//! （2026-11-26 14:26 产品级存储裁决）。差异口径（盘点 §差异明细，客户端侧兜底）：
//! D-BOO-01 读路径 search/findById/read 无 userId 隔离 → `books.user_id` 列溯源 +
//! 属主过滤索引已备，共享库呈现兜底（终裁后只改查询不改表）；D-BOO-02 上传 dedup 跨用户
//! 误 409 → 客户端上传前本地预检（同 user_id 下 title+format+file_size 近似）+ 409 提示
//! 「重命名或换格式重试」。**阅读进度不在本库**：BOO-04 服务端 ReadingProgress 投影落
//! meta.db §3.2 reading_progress（跨域进度唯一存储，本库不建第二份进度表）。
//! BOO-G03 position 无语义标定 → `bookmarks.position` 不透明串原样存取不解析。
//! 上传形态 = query 元数据 + octet-stream raw body（非 multipart，T-BOO-03 销项）。
//! 契约基线 = docs/交付方案/领域细分/书籍领域/契约盘点.md + 基线快照-v1.json；
//! DDL = 03 卷 §4.4（迁移 0009 逐字）；布局 = docs/交付方案/系统架构/代码目录与文件布局.md §4.3。
//!
//! db（M7-a）：book.db 本地缓存层绿地落地（照 vision M4-a/learn M5-a/music M6-a 同款范式）。
//! 表 = books（镜像）/ bookmarks / book_wants / book_downloads（本地优先与任务态）+
//! v_books_by_author 派生视图 + items 视图（COM-04/COM-11 六列契约定型）+ sync_outbox
//! （§5.1 逐字复用；**当前无登记同步实体**，实体随 M5 服务端扩展 + ADR 登记）+
//! schema_version；全仓储泛型 sqlx::Executor 兑现 P1 同库同事务。db 层不调网络
//! （契约基线仅约束表结构承接）；client/业务层归 M7-b/c。
//!
//! client（M7-b）：net 收敛态门面绿地落地（照 music M6-b client 三文件同构范式，
//! 经 learn M5-b / vision M4-b 闭环迁移）。动词面 = learn 同款五动词冻结构
//! get/get_query/post_json/put_json/delete_req + 上传链路 `post_file_query`
//! （upload = query title/author/format + raw octet-stream，非 multipart；
//! P1-2 文件经 net RawBody::File 分块流转发，禁整读堆）；
//! 禁实现 post_raw 裸形态 / stream_get / put_presigned（book 零裸字节读端点、
//! 零 presign PUT 消费点——read 回 presign JSON {bookId,format,url,
//! expiresInSeconds} TTL 900s）。auth 四线 Wire + login/pair 三动词复用全域
//! /api/auth/*（Host 信封）；discovery = mDNS 候选薄化层（04 §6.4）。D-BOO-01/02
//! 客户端兜底口径见 client/mod.rs 模块头；阅读进度投影落 meta.db 的 DB 落点与
//! 本地累积（bookmarks/book_wants/book_downloads）业务编排归 M7-c。
//!
//! library（M7-c）：书库读侧业务模块（BOO-01/24 + D-BOO-01/02 客户端兜底）——
//! 书架滚动翻页镜像刷新（无 total，满批续翻/短批终止）+ 本地优先读离线兜底；
//! 上传入库（本地预检 pdf/epub 闭集 + 100MB + 同属主 dedup → raw octet-stream
//! → 200 实体 upsert，409 文案兜底）；作者分组（v_books_by_author 本地派生暖
//! 缓存）；想读清单 book_wants 本地累积；items 六列视图聚合读口（业务层内联
//! SQL，db 层零改动）。
//!
//! reader（M7-c）：阅读器业务模块（BOO-11/12/13 + BOO-04 进度投影）——阅读
//! presign 直链（TTL 900s + 300s 预刷窗）+ 格式守卫（pdf/epub 闭集，DDL 为准
//! cbz 不进 v1，登记待裁）+ 进度双形态归一与 ReadingProgressStore 端口投影
//! （meta.db §3.2 真实现归 app 层后置注入）+ bookmarks 本地累积全链 + 排版四
//! 旋钮钳制（05 §368 四区间 + font_scale 叠加生效字号，视图态 JSON）+ 翻页派生
//! （BOO-13 一次操作生效）。
//!
//! epub（RT-1）：EPUB 容器**纯内存解析**（zip + quick-xml，R2 白名单两步走评审
//! 入列）——container.xml → OPF full-path → metadata/manifest/spine → 目录
//! （EPUB3 nav 优先、NCX 兜底）→ 内容文档 XHTML 抽取（BLOCK_TAGS 断段、剔
//! head、实体解码）；非内容 media-type 不进阅读序；空正文不占章号。
//!
//! page（RT-1）：宽度预算分页（05 §368 reader 排版页模型半）——em_per_page
//! em 预算（视口 × 排版四旋钮 × effective 字号纯函数；容量 em 恒等式 × 每字符
//! 宽窄权重，P-BOO-12 销项后口径）+ paginate_book 段落优先整段入页 +
//! locate_page 页首锚定位（FM-BOO-12 重排不丢阅读位置；
//! ANCHOR_CHARS 锚长沿用）。
//!
//! local（RT-1）：阅读本地优先门面（BookLocalStore）——EPUB 字节读取 + 书签
//! 本地累积（book.db bookmarks 表）+ 阅读进度投影（ReadingProgressStore 端口，
//! InMemory 默认；meta.db §3.2 真实现归 app 层后置注入）；藏 sqlx 于门面后。
//!
//! tts（M7-c）：朗读=当前页高亮跟读（BOO-14，播放非生成）——纯本地管线零端点
//! （slideshow 范式）：分句→FollowAlong 高亮状态机→媒体键段导航；SpeechOutput
//! 端口交 app 层音频栈（禁 TTS 依赖/禁音频文件产出，BOO-23 定位外）；
//! TtsConfig 两旋钮钳制 JSON；AudioExclusiveGuard 共享态插桩（05 §4.1 MED-18
//! 跨域裁决归 app/guard 层，与 music M6-c 同构镜像不自依赖）。

pub const CRATE_NAME: &str = "hermitix-book";
pub mod client;
pub mod db;
pub mod epub;
pub mod library;
pub mod local;
pub mod page;
pub mod reader;
pub mod tts;
