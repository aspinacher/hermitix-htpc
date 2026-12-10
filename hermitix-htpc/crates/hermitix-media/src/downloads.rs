//! downloads（M3-b 执行侧）：下载编排（net::download = **全域唯一下载实现**，02 §2.3/04 §6.3）。
//!
//! 边界（04 §6.3 铁律）：字节流一律经 `hermitix_net::download::DownloadEngine`
//! （TokenBucket 限速 / `.part`+`.part.meta` Range 续传 / 流式 sha256 / 崩溃恢复），
//! 域层**只做编排**：任务参数装配、sha256 复核、过期重取判定、进度回调；
//! 禁建第二套 HTTP 下载引擎（xtask B1 机校：禁 reqwest 直依赖）。
//!
//! 播放路径不经本模块（mpv 直连 proxy_url/直链，见 player.rs；04 §6.3 边界）。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use hermitix_net::download::{
    self, DownloadEngine, DownloadId, DownloadPriority, DownloadProgress, DownloadState,
    DownloadTask,
};

/// Range 头拼装（04 §6.3：`Range: bytes={start}-` 逐块追加；net 引擎 attempt 同款口径，
/// 域层固化形态防回归——值形如 `bytes=8192-`）。
pub fn range_header(start: u64) -> String {
    format!("bytes={start}-")
}

/// presign 直链过期判定（net::download::needs_renew 域层包装；
/// `None`=回包无 expires_at（不过期）；到期前 5 分钟预刷即返回 true，04 §6.2）。
pub fn link_needs_renew(expires_at_epoch_secs: Option<i64>, now_epoch_secs: i64) -> bool {
    match expires_at_epoch_secs {
        Some(e) => download::needs_renew(e, now_epoch_secs),
        None => false,
    }
}

/// presign 到期重取决策（04 §6.3 编排出口）：到期前 5 分钟 → `Refetch`（调用方经
/// client 重取 presign 后热替换），其余 → `Keep`（持旧直链续传）。
///
/// 【缺口】net::download 暂无 URL 热替换原语（`DownloadTask.url` 无 setter；
/// `cancel` 删 `.part`/`.meta`、同 id 重提交会双 worker 竞写同一 `.part`）——
/// 热替换需 net 层补 `replace_url(id, new_url)`，域层先落判定与决策。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewDecision {
    Keep,
    Refetch,
}

pub fn renew_decision(expires_at_epoch_secs: Option<i64>, now_epoch_secs: i64) -> RenewDecision {
    if link_needs_renew(expires_at_epoch_secs, now_epoch_secs) {
        RenewDecision::Refetch
    } else {
        RenewDecision::Keep
    }
}

/// sha256 十六进制比对（大小写不敏感 + trim；net 引擎完成时内部已核，
/// 此为域层预检/复核口径——例如暂停恢复后对 dest 复核）。
pub fn sha256_matches(expect_hex: &str, actual_hex: &str) -> bool {
    expect_hex.eq_ignore_ascii_case(actual_hex.trim())
}

/// 流式 sha256（64KB 块边读边算，禁整文件读内存；04 §6.3 同口径，to_hex 小写十六进制）。
pub async fn sha256_of_file(path: &Path) -> Result<String, std::io::Error> {
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncReadExt;
    let mut f = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(download::to_hex(&hasher.finalize()))
}

/// 域侧下载请求（装配入 net `DownloadTask` 的入参）。
#[derive(Debug, Clone)]
pub struct MediaDownloadRequest {
    /// presign 直链（带签名查询参数；**禁入日志**——走 `download::safe_url_for_log`）。
    pub url: String,
    /// 目标文件路径（`.part`/`.part.meta` 由引擎派生）。
    pub dest_path: PathBuf,
    /// 令牌桶出队优先级（默认 Background；播放心跳不走下载路径）。
    pub priority: DownloadPriority,
    /// 预期总字节（可选；缺省从响应头推断）。
    pub total_bytes: Option<u64>,
    /// 期望全量 sha256 十六进制（可选；引擎完成后流式核验，不符作废重下 ≤2 次）。
    pub sha256_expect: Option<String>,
    /// ⑱轮（Q-P29）：任务标题（展示用；**非敏感**——与 url 的签名参数级别不同）。
    ///
    /// None=未提供 → 下载页回落「下载任务 N」序号（**禁编造文件名**）。
    pub title: Option<String>,
    /// ㊸轮（Q-P31）：**条目 id**（非敏感；上层按条目判重用）。
    ///
    /// 落盘路径由 `download_file_name(media_id, format)` 派生 → **同一 media_id 的重复发起会得到
    /// 同一 dest_path** → 两个任务竞写同一 `.part`/`.part.meta`（本模块头注释已明写该竞态）。
    /// 故请求需携带 media_id，供 app 层**按条目判重**（**禁**用标题等弱键兜底）。
    pub media_id: Option<String>,
}

/// 请求 → `DownloadTask`（纯装配；引擎保留断点/重试/限速全部语义，零网络副作用）。
pub fn build_download_task(req: &MediaDownloadRequest) -> DownloadTask {
    let mut task = DownloadTask::new(req.url.clone(), req.dest_path.clone(), req.priority);
    if let Some(t) = req.total_bytes {
        task = task.with_total(t);
    }
    if let Some(s) = &req.sha256_expect {
        task = task.with_sha256(s.clone());
    }
    if let Some(title) = &req.title {
        task = task.with_title(title.clone());
    }
    if let Some(media_id) = &req.media_id {
        task = task.with_media_id(media_id.clone());
    }
    task
}

/// 进度回调类型（UI 进度条/通知；Send+Sync 供跨任务共享）。
pub type ProgressCallback = Arc<dyn Fn(DownloadProgress) + Send + Sync>;

/// 域侧下载编排器（持 `Arc<DownloadEngine>`；进程内引擎单实例语义由上层共享）。
pub struct MediaDownloads {
    engine: Arc<DownloadEngine>,
}

impl MediaDownloads {
    pub fn new(engine: Arc<DownloadEngine>) -> Self {
        MediaDownloads { engine }
    }

    pub fn engine(&self) -> &Arc<DownloadEngine> {
        &self.engine
    }

    /// 提交任务并入队（同 id 重提交=重新下载；返回域侧调度的 DownloadId）。
    pub async fn submit(&self, req: &MediaDownloadRequest) -> DownloadId {
        self.engine.submit(build_download_task(req)).await
    }

    pub async fn status(&self, id: DownloadId) -> Option<DownloadProgress> {
        self.engine.status(id).await
    }

    /// 暂停（停取令牌不杀任务；`.part` 保留续传，04 §6.3）。
    pub async fn pause(&self, id: DownloadId) -> bool {
        self.engine.pause(id).await
    }

    /// 恢复（从 `.part` 断点续传；Range 头由引擎按 meta 装配）。
    pub async fn resume(&self, id: DownloadId) -> bool {
        self.engine.resume(id).await
    }

    /// 取消（删 `.part`/`.meta`；已完成 dest 不动）。
    pub async fn cancel(&self, id: DownloadId) -> bool {
        self.engine.cancel(id).await
    }

    /// 崩溃恢复：扫描孤儿 `.part`（无 meta）→ 低优先级回收（04 §6.3；透传引擎实现）。
    pub async fn recover_purge(&self, dir: &Path) -> u64 {
        self.engine.recover_purge(dir).await
    }

    /// 进度回调：轮询式观察者（间隔参数化；终态 Done/Failed 自动收尾）。
    /// 任务不在表中（取消/移除路径）合成终态进度后返回，防无限轮询。
    pub async fn watch_progress(
        &self,
        id: DownloadId,
        interval_ms: u64,
        cb: ProgressCallback,
    ) -> DownloadProgress {
        loop {
            match self.engine.status(id).await {
                Some(p) => {
                    let done = matches!(p.state, DownloadState::Done | DownloadState::Failed(_));
                    cb(p.clone());
                    if done {
                        return p;
                    }
                }
                None => {
                    let gone = DownloadProgress {
                        id,
                        priority: DownloadPriority::Background,
                        received: 0,
                        total: None,
                        retry_count: 0,
                        state: DownloadState::Failed("下载任务不存在（已取消或移除）".into()),
                        sha256_ok: false,
                    };
                    cb(gone.clone());
                    return gone;
                }
            }
            tokio::time::sleep(Duration::from_millis(interval_ms)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Range 头拼装形态（04 §6.3：逐块追加 `bytes={start}-`）。
    #[test]
    fn range_header_shape() {
        assert_eq!(range_header(0), "bytes=0-");
        assert_eq!(range_header(1024), "bytes=1024-");
        assert_eq!(range_header(8 * 1024 * 1024), "bytes=8388608-");
    }

    /// presign 过期判定边界（net::download::needs_renew 口径：到期前 5 分钟即重取）。
    #[test]
    fn link_renew_boundaries() {
        let now = 1_700_000_000;
        assert!(
            !link_needs_renew(Some(now + 301), now),
            "到期前 >5 分钟不重取"
        );
        assert!(
            link_needs_renew(Some(now + 300), now),
            "到期前整 5 分钟即重取（边界含）"
        );
        assert!(link_needs_renew(Some(now - 1), now), "已过期必重取");
        assert!(!link_needs_renew(None, now), "无 expires_at 不过期");
    }

    /// 到期决策：与 link_needs_renew 同口径的二值出口（Keep/Refetch）。
    #[test]
    fn renew_decision_matches_boundaries() {
        let now = 1_700_000_000;
        assert_eq!(renew_decision(Some(now + 600), now), RenewDecision::Keep);
        assert_eq!(renew_decision(Some(now + 299), now), RenewDecision::Refetch);
        assert_eq!(renew_decision(Some(now - 1), now), RenewDecision::Refetch);
        assert_eq!(renew_decision(None, now), RenewDecision::Keep);
    }

    /// sha256 比对：大小写不敏感 + trim；不符即拒。
    #[test]
    fn sha256_comparison() {
        let expect = "2CF24DBA5FB0A30E26E83B2AC5B9E29E1B161E5C1FA7425E73043362938B9824";
        let actual = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824\n";
        assert!(sha256_matches(expect, actual));
        assert!(!sha256_matches(expect, "deadbeef"));
    }

    /// 流式 sha256 与已知常量对齐（sha256("hello")；验证分块读路径非整读）。
    #[tokio::test]
    async fn streaming_sha256_matches_constant() {
        let dir =
            hermitix_core::tmp::dir().join(format!("hermitix-media-dl-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let file = dir.join("hello.bin");
        tokio::fs::write(&file, b"hello").await.unwrap();
        let got = sha256_of_file(&file).await.unwrap();
        assert_eq!(
            got,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    /// 任务参数装配：URL/目标/优先级与可选 total/sha256 全量携带。
    #[test]
    fn task_assembly_carries_all_fields() {
        let req = MediaDownloadRequest {
            url: "https://host/api/x?token=SECRET".into(),
            dest_path: PathBuf::from("/tmp/movie.mkv"),
            priority: DownloadPriority::Background,
            total_bytes: Some(1024),
            sha256_expect: Some("abc123".into()),
            // ⑱轮（Q-P29）：标题随任务携带（**非敏感**；展示用）。
            title: Some("沙丘 3".into()),
            // ㊸轮（Q-P31）：条目 id 随任务携带（判重用；**非敏感**）。
            media_id: Some("m1".into()),
        };
        let t = build_download_task(&req);
        assert_eq!(t.url, req.url);
        assert_eq!(t.dest_path, PathBuf::from("/tmp/movie.mkv"));
        assert_eq!(t.priority, DownloadPriority::Background);
        assert_eq!(t.total_bytes, Some(1024));
        assert_eq!(t.sha256_expect.as_deref(), Some("abc123"));
        assert_eq!(t.title.as_deref(), Some("沙丘 3"));
        // ㊸轮（Q-P31）：条目 id 随任务携带（上层按条目判重的依据）。
        assert_eq!(t.media_id.as_deref(), Some("m1"));
        assert_eq!(t.retry_count, 0);

        // 无可选字段时零携带（缺省由引擎从响应头推断）。
        let bare = build_download_task(&MediaDownloadRequest {
            url: "https://host/a".into(),
            dest_path: PathBuf::from("/tmp/a"),
            priority: DownloadPriority::Transcode,
            total_bytes: None,
            sha256_expect: None,
            title: None,
            media_id: None,
        });
        assert!(bare.total_bytes.is_none());
        assert!(bare.sha256_expect.is_none());
        assert!(bare.title.is_none());
        // 反例：未提供条目 id → **不携带**（禁编造 → 此类任务不参与判重）。
        assert!(bare.media_id.is_none());
        assert_eq!(bare.priority, DownloadPriority::Transcode);
    }

    /// 续传接线口径：Content-Range 解析 + 断点 Range 头自洽（net 纯函数域层引用验证）。
    #[test]
    fn resume_wiring_uses_net_parser() {
        let (start, end, total) = download::parse_content_range("bytes 8192-16383/16384").unwrap();
        assert_eq!((start, end, total), (8192, 16383, Some(16384)));
        // 断点续传的 Range 头与解析到的 start 一致。
        assert_eq!(range_header(start), "bytes=8192-");
    }

    /// 日志脱敏接线：presign 签名 query 一律剥离（04 §6.3 铁律，域层引用同一函数）。
    #[test]
    fn presign_url_log_is_redacted() {
        let safe = download::safe_url_for_log(
            "https://host:8443/api/media/m1/stream?token=SECRET&seg=a.m3u8",
        );
        assert_eq!(safe, "https://host:8443/api/media/m1/stream");
        assert!(!safe.contains("SECRET"));
    }

    /// watch_progress：不存在的任务合成终态进度（防无限轮询）。
    #[tokio::test]
    async fn watch_missing_task_terminates() {
        let engine = Arc::new(DownloadEngine::new(0).unwrap());
        let dl = MediaDownloads::new(engine);
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let cb: ProgressCallback = Arc::new(move |p: DownloadProgress| {
            seen2.lock().unwrap().push(p);
        });
        let id = DownloadId::new();
        let final_p = dl.watch_progress(id, 1, cb).await;
        assert!(matches!(final_p.state, DownloadState::Failed(_)));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}
