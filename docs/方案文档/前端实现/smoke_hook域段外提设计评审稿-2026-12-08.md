# smoke_hook 域段外提设计评审稿（规则 22 遗留项）

> 状态：**设计评审稿**（未执行）；执行前提=用户认可方案或本轮评审通过。
> 背景：`crates/hermitix-ui/src/app/smoke_hook.rs` 1181 行（超 800 上限 47%），
> 六段域回归逻辑交织在 `connect_map` 嵌套闭包链内（app.rs:86 调用，单函数）。

## 一、捕获面分析（2026-12-08 扫描实证）

- 顶级句柄 let：**24 个**（stack/window/themes/settings/login/media/learn/session_label/status/log/
  vision_page/music_page/app/reader/reader_window/reader_scale_sync/root/panes 等）；
- 闭包内预克隆句柄：**约 15 个**（login_for_poll/reader_for_poll/media_for_refresh/
  learn_for_terminal/learn_for_fire/app_for_login/*_for_poll 族——Rc clone 防 move）；
- 跨段共享：六段（RT-5 句柄/RT-10 学习域/reader 重锁+字号/预克隆 TTS/RT-11 桥接/C-1 视频+登录）
  均引用同一批句柄，无单段私有集合。

## 二、外提方案（参数化）

每域段外提为独立 fn，签名形如：

```rust
fn smoke_learn_regression(
    stack: &UiStack, login: &LoginContext, learn: Option<&LearnPageContext>,
    app: &Application, session_label: &Label, status: &StatusBanner,
) { /* 原 RT-10 段体，捕获变量全部入参 */ }
```

- 预估参数化点：**约 20-30 个**（六段合计，含 Rc 克隆改引用传递）；
- 调用侧：`connect_map` 闭包体内改为顺序调用六个域段 fn（句柄引用直接传）。

## 三、风险与回归面

1. **行为回归**：六段断言链全部依赖闭包执行时序（map 信号首帧触发）；外提后调用顺序需逐段保持；
2. **捕获语义变化**：Rc clone → 引用传递，需确认无 move 语义破坏（预克隆句柄本为防 move，外提后自然消除）；
3. **回归判据**：cargo test 143 全过 + dev01 真机冒烟门 1（SCAN/nav/login 链）+ media/music/vision/learn/docs 各域 smoke 全 PASS。

## 四、成本收益

- 成本：约 1-2 轮 goal（每域段一验）；收益：smoke_hook 1181 → 各域卷 ≤400 行（规则 22 达标）+ 域段可独立导航；
- 替代案（已实施）：文件头六段导航表（规则 23 索引层）——可读性已治理，本外提为「尺寸达标」需求。

## 五、评审结论位

- [ ] 通过，按方案执行
- [ ] 暂缓（维持导航表现状）
- 评审人/日期：＿＿＿＿