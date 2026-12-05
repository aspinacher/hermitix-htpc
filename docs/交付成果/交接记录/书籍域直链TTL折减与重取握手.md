# T-BOO-02 客户端半：presign TTL 余量折减/过期重取握手销项交接记录

> 批次：T-BOO-02 客户端半（阅读/语音批剩项）；零服务端变更、零新依赖；范围=hermitix-book 域层 1 文件 + app 桥 1 文件 + 书籍域契约盘点。

## 1. 任务目标

销项 T-BOO-02 客户端半「presign TTL 900s 余量折减/过期重取握手未接」。原 `open_book` 链对 read 回包直链**零校验直提交下载**：客户端按「回包即可用、TTL=900s」假设工作，但服务端 `s3.presign-ttl-seconds` 可配（BookConfig TTL 可配）——TTL 被配低（如 30s）或时钟偏差致链临期时下载必挂且无恢复路径。目标：客户端折减判定 + 提交前筛链 + 下载失败过期重取握手三层收口；服务端 TTL 实证采样（M1 mockito）仍留联调项。

## 2. 完成范围

| 文件 | 行级 | 内容 |
| --- | --- | --- |
| `hermitix-htpc/crates/hermitix-book/src/reader.rs` | +27/−0 | 新 `link_ttl_unusable`（TTL < net `PRESIGN_RENEW_LEAD_SECS`=300s 判余量折减口径不可用）+ 单测 `link_ttl_unusable_respects_renew_lead`（900 可用/边界 300 可用/299 不可用/0 不可用） |
| `hermitix-htpc/app/src/reader.rs` | +105/−24 | 新 `fetch_fresh_link`（提交前两判筛链：TTL 下限 + 临期，回合内重取 ≤`OPEN_LINK_ATTEMPTS`=2 次，超限诚实失败）+ `wait_download`（原内联轮询抽取，Done/Failed/超时同口径）+ open_book 重接线：下载失败握手（`link_needs_renew` 命中 → 重取新链断点续传重提一次，`renewed` 门防震荡；非临期失败原样透传） |
| `docs/需求文档/领域细分/书籍领域/契约盘点.md` | +4/−3 | §4 T-BOO-02 标题标注客户端半销项（服务端实证采样仍留联调项）+ T-BOO-09 运行态 bullet 追加本项 |

## 3. 关键改动与决策

- **余量折减下限来源=推导非新硬编码**：可接受 TTL 下限直接取 net 域 `PRESIGN_RENEW_LEAD_SECS`（300s 预刷窗口）——低于预刷窗口的链连一次预刷都撑不满，客户端模型下不可用。拒绝把「60s」「120s」这类新阈值写死（反硬编码纪律）。
- **提交前筛链（防浪费下载回合）**：`fetch_fresh_link` 两判（`link_ttl_unusable` + `renew_decision`==Refetch），只看「链本身」；网络错误（read_link 失败）直接上抛不烧回合——错误与临期是两类问题，禁混。
- **下载失败过期重取握手（断点续传闭合）**：失败时 `link_needs_renew` 命中（链已临期/过期 → S3 presign 403）才重取重提；新任务同 dest → 引擎 `.part/.part.meta` + etag 一致性校验天然接续已收字节。整链限一次（`renewed` 门）：过期若持续（服务端 TTL 配错）第二次失败即透传，防重取震荡。非临期失败**不重取**——禁掩盖网络/服务端真实错误。
- **超时预算不变**：`OPEN_DOWNLOAD_TIMEOUT`=300s 从首次提交起算，重取不延期（总等待上限不因握手放大；900s TTL 内两次下载窗口的组合风险由 `renewed` 门 + 显式失败兜底）。

## 4. 验证方式及结果

- `cargo test -p hermitix-book`：**122 lib + 4 db-smoke 全绿**（新增 `link_ttl_unusable_respects_renew_lead`；reader 族 18 项）。
- `cargo test -p hermitix-app`：2 lib 全绿（app 测试为纯函数族，无 mockito 夹具先例；握手 glue 由域单测 + 冒烟覆盖，同仓库列表族验收惯例）。
- 冒烟（book 渠道）：**smoke-ok**（open_book 重接线后全链无回归）。
- `cargo fmt --all -- --check`：净；`cargo clippy --workspace --all-targets -- -D warnings`：0；xtask conflicts 11/11；check_docs 86 篇 PASS；audit_trace PASS。

## 5. 已知限制或风险

- 握手判定基于「服务端 expiresInSeconds 回包」与本地时钟；本地时钟大幅偏差（快进）时预刷窗口失真——属跨域时钟问题（同音乐/媒体预刷），不在本项范围。
- 断点续传依赖服务端 Range/HEAD 一致性（etag）；S3 presign 直链支持（引擎既有能力，media downloads 同款）。
- 未做「阅读中（下载完成后）URL 热替换」——当前域层 `renew_decision` 已出，但阅读中书籍已落本地盘、不再持链，无热替换场景（memo：R-ref 判定归调用方）。

## 6. 未完成事项

- 服务端 TTL 实证采样（M1 mockito 回填样本，联调期）；真机弱网大书下载过期重取握手回归。
- 其余队列不变：REL-1 首跑真实发版（等 GITEE_TOKEN）、C-3/C-4（阻塞真实 MySQL）、P-TTS-01/RT-6/P-RT-20/P-BOO-12 真机回归、UiMsg 通道/APP_ID/smoke 钩子终裁、W4+ rusqlite 重写批。

## 7. 后续接手所需上下文

- 代码锚：`hermitix-book/src/reader.rs::link_ttl_unusable`/`renew_decision`/`link_needs_renew`（域判定三件）；`app/src/reader.rs::fetch_fresh_link`（提交前筛链）/`wait_download`（下载等待抽取）/open_book 失败握手段（`renewed` 门）。
- 常量锚：`hermitix-net::download::PRESIGN_RENEW_LEAD_SECS`=300s（预刷窗口=TTL 下限来源）；`app OPEN_LINK_ATTEMPTS`=2/`OPEN_DOWNLOAD_TIMEOUT`=300s。
- 契约登记锚：`docs/需求文档/领域细分/书籍领域/契约盘点.md` §4 T-BOO-02（客户端半销项）+ T-BOO-09 bullet「presign TTL 余量折减/过期重取握手销项」。