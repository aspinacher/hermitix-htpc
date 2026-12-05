# ROM 扫描 crc32 流式化（P1-3）交接

> 批次：P1-3（内存治理 P1 队列第 3 项）｜日期：2026-12-03｜状态：收官

## 1. 任务目标

销项 07-内存治理方案 §3.3「有界但偏大的整读」行 P1-3：lobby ROM 扫描器
`crates/hermitix-lobby/src/scanner/mod.rs` 对 ≤64MB 文件 `std::fs::read`
整读后 `crc32fast::hash`（单文件峰值=全尺寸，64MB 封顶但堆抖动大），改
**流式 Hasher**（`crc32fast::Hasher` + 64KB 分块读入，堆峰值=单块 64KB）。
判定口径：07 §7「保持 ≤64MB 语义」——体积门槛、失败语义、计数字义
逐条不变，只改造读出方式。

## 2. 完成范围

- `crates/hermitix-lobby/src/scanner/mod.rs`：删 `std::fs::read` 整读点；
  新增 `hash_file_streaming(path) -> Option<u32>`（`File::open` →
  固定 64KB 缓冲循环 `read` → `Hasher::update` → `finalize`）与常量
  `HASH_CHUNK_BYTES = 64 * 1024`（域级常量，不跨 crate 引 net 同名值——
  scanner 不为此新增对 net 的耦合）；`scan_directory` 调用点改为
  `hash_file_streaming`（成功才 `hashed += 1`，同旧语义）。
- 测试（4 新）：`hash_file_streaming_matches_whole_read`（200KB 跨块与
  整读基线同哈希——基线仅在测试 fixture 上做）；`…_chunk_boundaries`
  （恰 1 块/恰 2 块/块+1，防 off-by-one 丢尾块或多读）；
  `…_empty_and_missing`（空文件 Some(0)、缺失 None）；
  `scan_directory_hashes_small_and_gates_oversize`（端到端：小文件出
  正确 crc32、超 `max_hash_bytes` 门槛文件 crc32=None 且不计 hashed、
  progress 计数正确；门槛压到 32B 测真语义，不为测大文件造 64MB）。
- 文档：07 §3.3 行改「已落地」+ P1-3 表格行标注。

## 3. 关键改动与决策

- **失败原子性保持**：旧 `fs::read` 读失败即整体失败；流式实现任一非
  `Interrupted` 块读失败即返 None（调用方不计 hashed）——「部分哈希」
  不存在，与旧语义一致。`ErrorKind::Interrupted` 按 std 惯例重试
  （`fs::read` 内部同样重试，对齐）。
- **cancel 语义不扩大**：只在 walkdir 条目边界检查 cancel（同旧），
  块循环内不加检查——本次范围仅限读出方式，cancel 响应粒度变化属
  独立议题（单文件 64MB 哈希耗时本就是旧态既有行为）。
- **常量同值不同源**：HASH_CHUNK_BYTES 与 net `RAW_STREAM_CHUNK_BYTES`
  同值 64KB，但在 lobby 域内独立定义（域常量跨 crate 引会造成 scanner
  对 net 的依赖，R1/R2 依赖洁癖）。

## 4. 验证方式及结果

- `cargo test -p hermitix-lobby`：**全绿**（117 lib + 同步/请求集成
  用例；4 新测试通过）。
- 红链证伪：临时把块循环退化为「只喂首块即 break」→
  `hash_file_streaming_matches_whole_read` 与 `…_chunk_boundaries`
  **双转红**（`Some(2141868243)` ≠ 基线 `Some(2806366533)`；boundary
  size 131072 同不等）→ `…_empty_and_missing` 仍绿（空/缺失不涉分块，
  符合预期）→ 复原复绿。证明跨块断言真在把关（非恒绿）。
- 门禁（随后）：fmt / clippy / workspace 测试 / xtask conflicts /
  check_docs / audit_trace 全绿后提交。

## 5. 已知限制或风险

- 分块读在极老/网络文件系统上比 `fs::read` 预分配略慢（多次 syscall），
  ROM 库规模（千级文件、单文件 ≤64MB）可接受；扫描器本就是 IO 密集
  后台任务。
- 体积门槛仍以 metadata size 判定（同旧）；metadata 与实际不一致的
  竞态下，流式读会按实际字节哈希（旧整读同样按实际读得字节），
  无行为差。

## 6. 未完成事项

- P1-5 无界缓存 grep 清零、P1-6 泄漏哨兵原型：队列原位。
- media presign 直传文件流变体：挂起（零消费点 + 真实 S3 联调缺位，
  随 C-3 接线）。

## 7. 后续接手所需上下文

- 扫描器契约（T-E5-02/03/04/05）与调用方（lobby 域同步/入库）见
  `crates/hermitix-lobby/src/scanner/mod.rs` 模块 doc；`ScanEntry.crc32`
  消费方按 Option 语义已存在（None=未哈希）。
- fixture 纪律同全域：`tempdir_in(hermitix_core::tmp::unique(…))`，
  禁裸 tempdir / OS temp（R8）。