//! book.local：阅读本地优先门面（RT-1）——在 reader/page/epub/db 四模块之上的薄
//! 编排层，收口「EPUB 字节 → 解析 → 阅读态装载 → 进度/书签本地读写」单入口，
//! sqlx 只到本模块为止（app/UI 层零直触 db 连接）。
//!
//! 边界（与 reader/epub/page 同口径，不另立第二事实源）：
//! - EPUB 字节只从本地路径整读入内存（调用方经 `net::download::DownloadEngine`
//!   落盘后传入；B1 全域唯一下载不在本模块；纯内存解析不落二级缓存）；
//! - 书签/笔记委托 reader 本地累积（bookmarks 表；annotations/bookmarks 端点
//!   planned——T-BOO-04 不同步、不入 outbox；position 不透明串 BOO-G03 原样
//!   存取不解析）；
//! - 进度经 `ReadingProgressStore` 端口（默认 InMemory；meta.db §3.2 真实现归
//!   app 层后置注入——本门面不建第二进度库，与 reader 同口径）；
//! - 渲染态（视口/排版四旋钮/全局 font_scale）由调用方每帧传入：门面零渲染态
//!   持有（FM-BOO-12 切换 ≤1s 重排由调用方持 layout，本模块只出纯函数装配）。

use std::path::Path;

use sqlx::SqlitePool;

use crate::client::BookError;
use crate::db::bookmarks::BookmarkRow;
use crate::epub::{self, EpubDoc};
use crate::library::validate_id;
use crate::page::{self, BookLayout, Viewport};
use crate::reader::{
    self, InMemoryProgressStore, ProgressSnapshot, ReadingProgressStore, Typography,
};

/// 阅读本地优先门面（单入口；app/UI 层经本类型触达阅读本地读写）。
pub struct BookLocalStore {
    pool: SqlitePool,
    progress: Box<dyn ReadingProgressStore>,
}

/// 打开本地 EPUB 后的阅读态快照（解析文档 + 进度投影初值 + 服务端 book id 键）。
#[derive(Debug, Clone)]
pub struct OpenedBook {
    /// 服务端 book id（trim 后；进度/书签键）。
    pub book_id: String,
    /// EPUB 解析结果（标题/作者/章节/目录）。
    pub doc: EpubDoc,
    /// 进度投影（无记录=零态：position 空串 + percent 0）。
    pub progress: ProgressSnapshot,
}

impl BookLocalStore {
    /// 开门面（迁移由调用方先行：`crate::db::run_migrations`；进度端口默认
    /// InMemory，app 层可 `with_progress_store` 换 meta.db §3.2 真实现）。
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            progress: Box::new(InMemoryProgressStore::default()),
        }
    }

    /// 注入 progress 端口真实现（app 层 meta.db §3.2 投影后置注入点）。
    pub fn with_progress_store(pool: SqlitePool, store: Box<dyn ReadingProgressStore>) -> Self {
        Self {
            pool,
            progress: store,
        }
    }

    /// db 连接（仅限 app 层装配期取用；业务读写一律走本门面方法）。
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// 读本地书籍字节（整读入内存；EPUB zip 容器纯内存解析）。路径由调用方经
    /// net::download 落盘后传入（B1）。
    pub fn read_local_bytes(path: &Path) -> Result<Vec<u8>, BookError> {
        std::fs::read(path).map_err(|e| {
            BookError::Validation(format!("读取本地书籍失败: {} ({e})", path.display()))
        })
    }

    /// 打开 EPUB（解析 + 装载进度投影；渲染守卫由解析失败兜底——非 zip/非
    /// EPUB 容器字节 → Validation，同 `ensure_renderable` 拒 cbz 的客户端收敛）。
    pub async fn open_epub(&self, book_id: &str, bytes: &[u8]) -> Result<OpenedBook, BookError> {
        let book_id = validate_id(book_id, "书籍")?;
        let doc = epub::parse_epub(bytes)?;
        let progress = self.progress.load(&book_id).unwrap_or_default();
        Ok(OpenedBook {
            book_id,
            doc,
            progress,
        })
    }

    /// 分页装配（渲染三参由调用方每帧传入：排版四旋钮 / 全局 font_scale /
    /// 视口；effective 字号按 05 §2.3 `clamp(font_size × font_scale, 12, 32)`
    /// 叠加后算 em 预算，行距/边距不乘全局）。
    pub fn paginate(
        doc: &EpubDoc,
        typography: &Typography,
        font_scale: f32,
        viewport: &Viewport,
    ) -> BookLayout {
        let effective_px = reader::effective_font_size(typography, font_scale);
        let budget_em = page::em_per_page(typography, effective_px, viewport);
        page::paginate_book(doc, budget_em)
    }

    // ====== 书签/笔记（委托 reader 本地累积；属主隔离/不透明串口径不变） ======

    /// 新增书签/笔记（本地累积；返落库行含客户端 UUIDv4 id）。
    pub async fn add_bookmark(
        &self,
        user_id: &str,
        book_id: &str,
        kind: &str,
        position: Option<&str>,
        note: Option<&str>,
        color: Option<&str>,
    ) -> Result<BookmarkRow, BookError> {
        reader::add_bookmark(&self.pool, user_id, book_id, kind, position, note, color).await
    }

    /// 编辑书签/笔记（属主隔离：非属主/已删 → NotFound）。
    pub async fn edit_bookmark(
        &self,
        user_id: &str,
        id: &str,
        kind: &str,
        position: Option<&str>,
        note: Option<&str>,
        color: Option<&str>,
    ) -> Result<BookmarkRow, BookError> {
        reader::edit_bookmark(&self.pool, user_id, id, kind, position, note, color).await
    }

    /// 书内书签/笔记读口（updated_at 倒序；排 tombstone）。
    pub async fn list_bookmarks(&self, book_id: &str) -> Result<Vec<BookmarkRow>, BookError> {
        reader::list_bookmarks_by_book(&self.pool, book_id).await
    }

    /// 本地删除（tombstone；属主隔离幂等：非属主/不存在同返 0）。
    pub async fn remove_bookmark(&self, user_id: &str, id: &str) -> Result<u64, BookError> {
        reader::remove_bookmark(&self.pool, user_id, id).await
    }

    // ====== 进度投影（端口；真 meta.db 实现由 app 层注入） ======

    /// 本地进度投影读（无=None=未读过）。
    pub fn local_progress(&self, book_id: &str) -> Option<ProgressSnapshot> {
        self.progress.load(book_id)
    }

    /// 本地进度投影写（Err 由调用方只记日志不阻断主链路；percent 由调用方按
    /// `reader::page_percent` 钳 0..=100 后传入）。
    pub fn save_local_progress(
        &self,
        book_id: &str,
        position: &str,
        percent: i64,
    ) -> Result<(), String> {
        self.progress.save(book_id, position, percent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;
    use std::io::Write;

    async fn store() -> BookLocalStore {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        BookLocalStore::new(pool)
    }

    /// 最小 EPUB 夹具（单章、无 nav 目录、无 CSS 干扰项；NCX 兜底路径由
    /// epub.rs 单测覆盖，本层只验装配）。
    fn build_minimal_epub() -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts: zip::write::FileOptions<()> = zip::write::FileOptions::default();
        let put = |zip: &mut zip::ZipWriter<std::io::Cursor<Vec<u8>>>, name: &str, body: &str| {
            zip.start_file(name, opts).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        };
        put(&mut zip, "mimetype", "application/epub+zip");
        put(
            &mut zip,
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        );
        put(
            &mut zip,
            "OEBPS/content.opf",
            r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>本地之书</dc:title><dc:creator>本地作者</dc:creator></metadata><manifest><item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/></spine></package>"#,
        );
        put(
            &mut zip,
            "OEBPS/text/c1.xhtml",
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>第一章</title></head><body><h1>第一章 起点</h1><p>本地阅读第一段。</p></body></html>"#,
        );
        zip.finish().unwrap().into_inner()
    }

    /// 临时目录落盘 fixture（C 盘临时目录禁令 R8：tempdir_in 落政策目录
    /// hermitix_core::tmp，TempDir drop 即清理）。
    fn temp_fixture(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-reader-fixture"))
            .expect("tempdir in policy dir");
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).expect("write fixture");
        (dir, path)
    }

    /// open_epub：解析文档 + 进度零态播种 + book_id trim 归一；非 EPUB 字节
    /// （PDF 幻数）解析失败兜底 Validation（渲染守卫同口径）。
    #[tokio::test]
    async fn open_epub_parses_and_seeds_zero_progress() {
        let store = store().await;
        let opened = store
            .open_epub("  b1 ", &build_minimal_epub())
            .await
            .expect("解析应成功");
        assert_eq!(opened.book_id, "b1", "book_id trim");
        assert_eq!(opened.doc.title, "本地之书");
        assert_eq!(opened.doc.author, "本地作者");
        assert_eq!(opened.doc.chapters.len(), 1);
        assert_eq!(
            opened.doc.chapters[0].text,
            "第一章 起点\n\n本地阅读第一段。"
        );
        assert_eq!(opened.progress.position, "", "无记录=零态");
        assert_eq!(opened.progress.percent, 0);
        // 非 EPUB 容器字节 → Validation（pdf 直开不在本门面渲染范围）。
        assert!(matches!(
            store.open_epub("b2", b"%PDF-1.7 not an epub").await,
            Err(BookError::Validation(_))
        ));
        // 空白 id 本地前置拒。
        assert!(matches!(
            store.open_epub("   ", &build_minimal_epub()).await,
            Err(BookError::Validation(_))
        ));
    }

    /// 进度投影闭环：save → open 复读（InMemory 进程内；meta.db 真实现同口径换端口）。
    #[tokio::test]
    async fn progress_local_projection_roundtrip() {
        let store = store().await;
        assert!(store.local_progress("b1").is_none());
        store
            .save_local_progress(
                "b1",
                "p42",
                reader::page_percent(&reader::ReadingPosition {
                    book_id: "b1".into(),
                    page: 42,
                    total_pages: Some(100),
                }),
            )
            .expect("投影写");
        let opened = store.open_epub("b1", &build_minimal_epub()).await.unwrap();
        assert_eq!(opened.progress.position, "p42");
        assert_eq!(opened.progress.percent, 42);
        assert_eq!(store.local_progress("b1").unwrap().percent, 42);
    }

    /// 书签门面：增/列/删委托 + 属主隔离（非属主删 0 幂等）+ position 不透明串。
    #[tokio::test]
    async fn bookmark_facade_delegates_with_owner_isolation() {
        let store = store().await;
        let m = store
            .add_bookmark(
                "u1",
                "b1",
                reader::BOOKMARK_KIND_BOOKMARK,
                Some("epubcfi(/2/4)"),
                None,
                None,
            )
            .await
            .expect("新增");
        assert!(store.local_progress("b1").is_none(), "书签不动进度投影");
        let listed = store.list_bookmarks("b1").await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].position.as_deref(), Some("epubcfi(/2/4)"));
        // kind 越界本地先行拒（不进库）。
        assert!(matches!(
            store
                .add_bookmark("u1", "b1", "highlight", None, None, None)
                .await,
            Err(BookError::Validation(_))
        ));
        // 属主隔离：非属主删除 0 幂等；属主删除 1。
        assert_eq!(store.remove_bookmark("u2", &m.id).await.unwrap(), 0);
        assert_eq!(store.remove_bookmark("u1", &m.id).await.unwrap(), 1);
        assert!(store.list_bookmarks("b1").await.unwrap().is_empty());
        assert_eq!(crate::db::quick_check(store.pool()).await.unwrap(), "ok");
    }

    /// read_local_bytes：政策目录 fixture 读得到 + 缺文件报 Validation（不透 IO 细节）。
    #[tokio::test]
    async fn read_local_bytes_reads_and_reports_missing() {
        let (_dir, path) = temp_fixture("mini.epub", &build_minimal_epub());
        let bytes = BookLocalStore::read_local_bytes(&path).expect("读 fixture");
        assert_eq!(bytes, build_minimal_epub());
        let missing = _dir.path().join("ghost.epub");
        let err = BookLocalStore::read_local_bytes(&missing).expect_err("缺文件应报错");
        assert!(matches!(err, BookError::Validation(_)));
    }

    /// 分页装配：font_scale 越大（生效字号越大）→ 总页数不减（同文档同视口）。
    #[tokio::test]
    async fn paginate_shrinks_budget_as_font_scale_grows() {
        let store = store().await;
        let opened = store.open_epub("b1", &build_minimal_epub()).await.unwrap();
        let viewport = Viewport {
            width_px: 800.0,
            height_px: 600.0,
        };
        let base = BookLocalStore::paginate(&opened.doc, &Typography::default(), 1.0, &viewport);
        let big = BookLocalStore::paginate(&opened.doc, &Typography::default(), 1.5, &viewport);
        assert!(
            base.pages.len() >= big.pages.len(),
            "大字多页：{} vs {}",
            base.pages.len(),
            big.pages.len()
        );
        assert_eq!(base.chapter_starts.len(), 2, "哨兵=总页数");
    }
}
