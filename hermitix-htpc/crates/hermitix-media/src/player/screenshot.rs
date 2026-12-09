//! 截图命令（⑰轮 · Q-P21-S「S 截图」）。
//!
//! 关键口径：
//! - mpv 命令：`screenshot-to-file <filename>`（**不传 flags** → 默认只含视频画面，
//!   不含字幕；含字幕属实现细节 → 登记 Q-P46）；
//! - **命令成功 ≠ 文件已写**（mpv 异步写文件）→ 本模块**只负责发命令**，
//!   「文件真出现」由 app 层轮询判定（禁「发完就报成功」）；
//! - **不自持**「已截图」态（禁状态与文件实况分裂）。

impl super::session::MpvSession {
    /// ⑰轮（Q-P21-S）：请求 mpv 截图到指定文件（mpv `screenshot-to-file <path>`）。
    ///
    /// 写 stdin 失败 → `Err`（**禁假截图**）。**成功仅代表命令已发出**——
    /// 文件是否真写出由上层轮询判定。
    pub async fn screenshot_to_file(&mut self, path: &str) -> Result<(), String> {
        self.send_command(&super::session::mpv_command_json(
            "screenshot-to-file",
            &[path],
        ))
        .await
        .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::super::session::mpv_command_json;

    /// ⑰轮（Q-P21-S）：命令构造（正例：命令名 + 路径；反例：**不带 flags** → 默认 video）。
    #[test]
    fn screenshot_command_shape_has_no_flags() {
        let command = mpv_command_json("screenshot-to-file", &["C:/cache/shot.png"]);
        let args = command.get("command").and_then(|value| value.as_array());
        let args = args.expect("应有 command 数组");
        assert_eq!(args.len(), 2, "命令名 + 路径（禁夹带 flags）");
        assert_eq!(args[0].as_str(), Some("screenshot-to-file"));
        assert_eq!(args[1].as_str(), Some("C:/cache/shot.png"));
    }
}
