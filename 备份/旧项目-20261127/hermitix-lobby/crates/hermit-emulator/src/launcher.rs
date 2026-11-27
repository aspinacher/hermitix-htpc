//! 安全启动器（T-E6-03）：argv 数组直接构造进程，禁止 shell 拼接（ADR-003）。
use std::process::{Child, Command, Stdio};

#[derive(Debug)]
pub struct LaunchRequest {
    pub program: String,
    pub args: Vec<String>,
    pub workdir: Option<String>,
}

#[derive(Debug)]
pub struct LaunchedProcess {
    pub child: Child,
}

/// 解析程序路径：绝对/相对存在即用；否则在 PATH 中查找（与系统 Shell 行为一致）。
fn resolve_program(program: &str) -> Result<std::path::PathBuf, String> {
    let direct = std::path::Path::new(program);
    if direct.exists() {
        return Ok(direct.to_path_buf());
    }
    let pathext =
        std::env::var("PATHEXT").unwrap_or_else(|_| String::from(".COM;.EXE;.BAT;.CMD"));
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if program.contains('.') {
                let candidate = dir.join(program);
                if candidate.exists() {
                    return Ok(candidate);
                }
            } else {
                for ext in pathext.split(';') {
                    let candidate = dir.join(format!("{program}{ext}"));
                    if candidate.exists() {
                        return Ok(candidate);
                    }
                }
            }
        }
    }
    Err(format!("可执行文件不存在：{program}"))
}

/// 启动外部进程。程序路径必须存在；参数为 argv 数组（已由模板引擎展开）。
pub fn launch(req: &LaunchRequest) -> Result<LaunchedProcess, String> {
    let program = resolve_program(&req.program)?;
    let mut cmd = Command::new(program);
    cmd.args(&req.args);
    cmd.stdin(Stdio::null());
    if let Some(wd) = &req.workdir {
        cmd.current_dir(wd);
    }
    let child = cmd.spawn().map_err(|e| format!("启动失败：{e}"))?;
    Ok(LaunchedProcess { child })
}

impl LaunchedProcess {
    /// 阻塞等待进程退出并返回退出码（应在后台线程调用）。
    pub fn wait(mut self) -> Option<i32> {
        self.child.wait().ok().and_then(|s| s.code())
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }
}
