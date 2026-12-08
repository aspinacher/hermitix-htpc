//! 阅读桥（阅读/语音批 RT-4：app 侧阅读宿主组装）。
//!
//! 纪律（02 §5/R5，同 media 桥范式）：app 零业务逻辑——网络执行收敛在本桥借用
//! 的 tokio runtime（登录桥 worker 池）+ hermitix-book 域函数之上；
//! `hermitix_ui::reader` 只做页面呈现、输入归一与结果反馈，零网络直连。
//! 本模块零 GTK 直连（桥结构体全部 Send，跨 tokio 任务经 `Arc` 共享）。
//!
//! 打开链路（OpenBook 全链，B1 全域唯一下载）：
//! 会话令牌快照 → `BookClient::connect_with_tokens`（与登录会话共享令牌库，
//! net 401 单飞刷新同源生效，D-C-01 同款）→ `reader::read_link` presign JSON
//! → 格式守卫（DDL 闭集 pdf/epub，cbz 拒；本批渲染范围仅 EPUB，pdf 显式拒）
//! → `net::download::DownloadEngine`（Interactive 优先级）落盘
//! `<profile>/cache/book/{id}.epub` → 轮询终态 → `BookLocalStore::open_epub`
//! → `Loaded`。进度投影端口（`InMemoryProgressStore`）由桥持实例并经薄适配器
//! 注入门面：open_epub 读投影与 save_progress 写投影同源（meta.db §3.2 真
//! 实现后置注入点）。
//!
//! 配置权威源（D-RT-13/14）：font_scale/阅读四旋钮/朗读两旋钮一律以
//! ConfigStore 为权威（executor 在 GTK 线程每请求现读快照后移入 tokio，同
//! server_url 模式）——请求载荷携带的同名字段只是 UI 预览初值，桥侧覆盖。
//! 四旋钮/两旋钮稳态变更（Repaginate/TtsStart 收敛后）同步落盘
//! `ConfigStore::save_reader_prefs`/`save_tts_prefs`（GTK 线程同步写，同设置页
//! on_save 范式；同值跳过——防开书即把「未配置」写成显式缺省）。
//! user_id 为实时单元（`session::UserIdCell`，登录成功写/登出清）——构造期
//! 快照会永久 None 使书签 gate 结构性失效。
//!
//! 渠道门：`#[cfg(all(feature = "book", feature = "lobby"))]`（main.rs 挂载）——
//! 缺 book 域客户端或无 lobby 登录会话均显式回落 None（禁渠道外假功能；
//! standard 渠道无 book 特性，reader_context 恒 None，书籍页给未启用反馈）。

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::OnceCell;

use hermitix_core::config::{ConfigStore, ReaderPrefs, TtsPrefs};
use hermitix_core::profile::Profile;
use hermitix_net::download::{
    DownloadEngine, DownloadId, DownloadPriority, DownloadState, DownloadTask,
};
use hermitix_net::TokenStore;

use hermitix_book::client::{BookClient, BookError};
use hermitix_book::db;
use hermitix_book::db::bookmarks::BookmarkRow as DomainBookmarkRow;
use hermitix_book::epub::{self, EpubDoc};
use hermitix_book::local::BookLocalStore;
use hermitix_book::page::{
    self, BookLayout, PageView as DomainPageView, Viewport as DomainViewport, ANCHOR_CHARS,
};
use hermitix_book::reader::{
    self, InMemoryProgressStore, ProgressSnapshot, ReaderTheme, ReadingPosition,
    ReadingProgressStore, RenewDecision, Typography,
};
use hermitix_book::tts::{self, FollowAlong, SpeechOutput, TtsConfig as DomainTtsConfig, TtsState};

use hermitix_ui::reader::{
    reader_request_label, BookmarkRow, LoadedBook, PageView, ReaderEvent, ReaderPageContext,
    ReaderRequest, ReaderRequestFn, ReaderTtsState, ReadingPosition as UiPosition, TocRow,
    Typography as UiTypography, Viewport,
};
// clippy result_large_err：ReaderEvent 事件枚举含多域载荷（232B）——
// app↔ui 事件通道既定契约，禁为收窄 Err 改事件结构（反不兼容旧代码纪律）。
// （2026-12-09 归位：此说明原在 reader/bridge.rs 末尾悬空未接住条目，
// 致 rustfmt 无法解析该模块；移至 ReaderEvent 的 app 侧引用处。）

mod bridge;
mod convert;
mod session;
mod shared;
mod tts;

pub use bridge::context;

use convert::*;
use session::*;
use shared::*;
use tts::*;
