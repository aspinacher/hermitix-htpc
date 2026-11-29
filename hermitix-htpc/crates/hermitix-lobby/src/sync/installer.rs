//! 包安装器（T-E7-06~12）：按 OS 解压到受管目录、档案注册、更新回滚、卸载。
//! M2 拍平：1:1 迁入零逻辑改动（zip crate 解包 + zip slip 防护 + 外部 tar + sysinfo 磁盘预检）。
use std::path::{Path, PathBuf};

pub struct InstallRequest {
    pub package_id: String,
    pub version: String,
    pub release_id: String,
    pub archive_bytes: Vec<u8>,
    pub format: String,
    pub managed_dir: PathBuf,
}

pub struct InstallResult {
    pub install_dir: PathBuf,
    pub success: bool,
    pub error: Option<String>,
}

/// 安装包到受管目录：{managed_dir}/{package_id}/{version}/
pub fn install_package(req: &InstallRequest) -> InstallResult {
    let target = req.managed_dir.join(&req.package_id).join(&req.version);
    if target.exists() {
        // 已有旧版本，先移除（回滚时恢复旧目录）
        let _ = std::fs::remove_dir_all(&target);
    }
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    match req.format.as_str() {
        "zip" => install_zip(&req.archive_bytes, &target),
        "tar.gz" => install_tar_gz(&req.archive_bytes, &target),
        _ => InstallResult {
            install_dir: target,
            success: false,
            error: Some(format!("不支持的格式：{}", req.format)),
        },
    }
}

/// 解压 ZIP 到目标目录（纯 Rust，无外部依赖——使用内置 zip 解析）。
/// MVP 阶段：仅处理无压缩（stored）和 deflate 的 .zip 文件。
/// 生产环境应换 zip crate。
fn install_zip(bytes: &[u8], target: &Path) -> InstallResult {
    let mut archive = match zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())) {
        Ok(a) => a,
        Err(e) => {
            return InstallResult {
                install_dir: target.to_path_buf(),
                success: false,
                error: Some(format!("zip 打开失败：{e}")),
            };
        }
    };
    let _ = std::fs::create_dir_all(target);
    for i in 0..archive.len() {
        let mut f = match archive.by_index(i) {
            Ok(f) => f,
            Err(e) => {
                return InstallResult {
                    install_dir: target.to_path_buf(),
                    success: false,
                    error: Some(format!("zip 条目 {i} 读取失败：{e}")),
                };
            }
        };
        // zip slip 防护：拒绝绝对路径/盘符/.. 穿越/空名
        let Some(parts) = safe_entry_name(f.name()) else {
            return InstallResult {
                install_dir: target.to_path_buf(),
                success: false,
                error: Some(format!("不安全的条目名：{}", f.name())),
            };
        };
        let mut out_path = target.to_path_buf();
        for p in &parts {
            out_path = out_path.join(p);
        }
        if f.is_dir() {
            if let Err(e) = std::fs::create_dir_all(&out_path) {
                return InstallResult {
                    install_dir: target.to_path_buf(),
                    success: false,
                    error: Some(format!("创建目录失败：{e}")),
                };
            }
            continue;
        }
        if let Some(parent) = out_path.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                return InstallResult {
                    install_dir: target.to_path_buf(),
                    success: false,
                    error: Some(format!("创建父目录失败：{e}")),
                };
            }
        }
        let mut out = match std::fs::File::create(&out_path) {
            Ok(f) => f,
            Err(e) => {
                return InstallResult {
                    install_dir: target.to_path_buf(),
                    success: false,
                    error: Some(format!("创建文件失败：{e}")),
                };
            }
        };
        if let Err(e) = std::io::copy(&mut f, &mut out) {
            return InstallResult {
                install_dir: target.to_path_buf(),
                success: false,
                error: Some(format!("写入文件失败：{e}")),
            };
        }
        drop(out);
        // Unix 可执行位（Windows no-op）
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Some(mode) = f.mode() {
                if mode & 0o111 != 0 {
                    let _ =
                        std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(mode));
                }
            }
        }
    }
    InstallResult {
        install_dir: target.to_path_buf(),
        success: true,
        error: None,
    }
}

/// 校验 zip 条目名安全性（zip slip 防护）：
/// 拒绝空名、绝对路径（/ 开头）、盘符路径（C:）、`..` 穿越；
/// 返回规范化后的相对路径组件（已去 `.` 与空段）。
fn safe_entry_name(name: &str) -> Option<Vec<String>> {
    let normalized = name.replace('\\', "/");
    if normalized.is_empty() {
        return None;
    }
    if normalized.starts_with('/') {
        return None;
    }
    let b = normalized.as_bytes();
    if b.len() >= 2 && b[1] == b':' {
        return None; // 盘符路径（C:/...）
    }
    let mut parts = Vec::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg.to_string());
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts)
}

/// 解压 tar.gz（Linux/macOS 用系统 tar 命令，避免额外依赖）。
fn install_tar_gz(bytes: &[u8], target: &Path) -> InstallResult {
    let tmp = target
        .parent()
        .unwrap_or(Path::new("/tmp"))
        .join(".hermit-tmp.tar.gz");
    if let Err(e) = std::fs::write(&tmp, bytes) {
        return InstallResult {
            install_dir: target.to_path_buf(),
            success: false,
            error: Some(format!("write tmp: {e}")),
        };
    }
    let _ = std::fs::create_dir_all(target);
    let output = std::process::Command::new("tar")
        .args([
            "-xzf",
            tmp.to_str().unwrap_or(""),
            "-C",
            target.to_str().unwrap_or(""),
        ])
        .output();
    let _ = std::fs::remove_file(&tmp);
    match output {
        Ok(o) if o.status.success() => InstallResult {
            install_dir: target.to_path_buf(),
            success: true,
            error: None,
        },
        Ok(o) => InstallResult {
            install_dir: target.to_path_buf(),
            success: false,
            error: Some(String::from_utf8_lossy(&o.stderr).to_string()),
        },
        Err(e) => InstallResult {
            install_dir: target.to_path_buf(),
            success: false,
            error: Some(format!("tar: {e}")),
        },
    }
}

/// 卸载：删除受管目录（T-E7-12）。
pub fn uninstall(managed_dir: &Path, package_id: &str) -> Result<(), String> {
    let dir = managed_dir.join(package_id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("uninstall: {e}"))?;
    }
    Ok(())
}

/// 回滚：将 previous_version 的目录内容替换到 current（T-E7-11）。
pub fn rollback(
    managed_dir: &Path,
    package_id: &str,
    current_version: &str,
    previous_version: &str,
) -> Result<(), String> {
    let pkg_dir = managed_dir.join(package_id);
    let cur_dir = pkg_dir.join(current_version);
    let prev_dir = pkg_dir.join(previous_version);
    let bak_dir = pkg_dir.join(format!("{current_version}.bak"));
    if !prev_dir.exists() {
        return Err(format!("回滚目标不存在：{}", prev_dir.display()));
    }
    let _ = std::fs::remove_dir_all(&bak_dir);
    // 1) current → bak
    if let Err(e) = std::fs::rename(&cur_dir, &bak_dir) {
        return Err(format!("回滚失败（备份当前版本）：{e}"));
    }
    // 2) prev → current（失败则恢复 bak）
    if let Err(e) = std::fs::rename(&prev_dir, &cur_dir) {
        let _ = std::fs::rename(&bak_dir, &cur_dir);
        return Err(format!("回滚失败（切换旧版本）：{e}"));
    }
    // 3) 删 bak（失败不影响回滚结果）
    let _ = std::fs::remove_dir_all(&bak_dir);
    Ok(())
}

/// 磁盘空间预检（T-E7-13）。
pub fn check_disk_space(managed_dir: &Path, required_bytes: u64) -> Result<(), String> {
    let dir_abs = std::fs::canonicalize(managed_dir).unwrap_or_else(|_| managed_dir.to_path_buf());
    let dir_str = dir_abs.to_string_lossy().to_string();
    let dir_str_raw = dir_str.to_string();
    // Windows canonicalize 带 \\\\?\ UNC 前缀，与 sysinfo 挂载点（C:/）不可直接前缀匹配
    let dir_str = dir_str_raw.strip_prefix("\\\\?\\").unwrap_or(&dir_str_raw);
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut avail: Option<u64> = None;
    let mut best_len = 0usize;
    for d in disks.list() {
        let mp = d.mount_point().to_string_lossy().to_string();
        if dir_str.starts_with(&mp) && mp.len() > best_len {
            avail = Some(d.available_space());
            best_len = mp.len();
        }
    }
    let Some(avail) = avail else {
        return Err(String::from("找不到托管目录所在磁盘"));
    };
    if required_bytes > 0 && avail < required_bytes {
        return Err(format!(
            "磁盘空间不足：需 {:.1} MB，可用 {:.1} MB",
            required_bytes as f64 / 1048576.0,
            avail as f64 / 1048576.0
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// deflate zip fixture：a.txt / dir/b.txt / dir/empty/
    fn zip_fixture() -> Vec<u8> {
        let mut w = zip::write::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        w.start_file("a.txt", opts).unwrap();
        w.write_all(b"hello-a").unwrap();
        w.start_file("dir/b.txt", opts).unwrap();
        w.write_all(b"hello-b").unwrap();
        w.add_directory("dir/empty/", opts).unwrap();
        w.finish().unwrap().into_inner()
    }

    fn zip_fixture_stored() -> Vec<u8> {
        let mut w = zip::write::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        w.start_file("s.txt", opts).unwrap();
        w.write_all(b"stored-data").unwrap();
        w.finish().unwrap().into_inner()
    }

    fn zip_fixture_evil() -> Vec<u8> {
        let mut w = zip::write::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file("../evil.txt", opts).unwrap();
        w.write_all(b"pwn").unwrap();
        w.finish().unwrap().into_inner()
    }

    #[cfg(unix)]
    fn zip_fixture_exec() -> Vec<u8> {
        let mut w = zip::write::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
        w.start_file("run.sh", opts).unwrap();
        w.write_all(b"#!/bin/sh\n").unwrap();
        w.finish().unwrap().into_inner()
    }

    fn tmp(tag: &str) -> std::path::PathBuf {
        let d = hermitix_core::tmp::dir().join(format!("hermit-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn install_zip_extracts_nested_content() {
        let dir = tmp("z1");
        let req = InstallRequest {
            package_id: String::from("pkg"),
            version: String::from("1.0"),
            release_id: String::from("r1"),
            archive_bytes: zip_fixture(),
            format: String::from("zip"),
            managed_dir: dir.clone(),
        };
        let r = install_package(&req);
        assert!(r.success, "{:?}", r.error);
        let base = r.install_dir;
        assert_eq!(
            std::fs::read_to_string(base.join("a.txt")).unwrap(),
            "hello-a"
        );
        assert_eq!(
            std::fs::read_to_string(base.join("dir/b.txt")).unwrap(),
            "hello-b"
        );
        assert!(base.join("dir/empty").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_zip_stored_format() {
        let dir = tmp("z3");
        let req = InstallRequest {
            package_id: String::from("pkg"),
            version: String::from("1.0"),
            release_id: String::from("r3"),
            archive_bytes: zip_fixture_stored(),
            format: String::from("zip"),
            managed_dir: dir.clone(),
        };
        let r = install_package(&req);
        assert!(r.success, "{:?}", r.error);
        assert_eq!(
            std::fs::read_to_string(r.install_dir.join("s.txt")).unwrap(),
            "stored-data"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_zip_rejects_path_traversal() {
        let dir = tmp("z2");
        let req = InstallRequest {
            package_id: String::from("pkg"),
            version: String::from("1.0"),
            release_id: String::from("r2"),
            archive_bytes: zip_fixture_evil(),
            format: String::from("zip"),
            managed_dir: dir.clone(),
        };
        let r = install_package(&req);
        assert!(!r.success);
        assert!(r.error.unwrap().contains("不安全的条目名"));
        assert!(
            !dir.join("evil.txt").exists(),
            "zip slip：目录外不得生成文件"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn install_zip_preserves_exec_bit() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp("z4");
        let req = InstallRequest {
            package_id: String::from("pkg"),
            version: String::from("1.0"),
            release_id: String::from("r4"),
            archive_bytes: zip_fixture_exec(),
            format: String::from("zip"),
            managed_dir: dir.clone(),
        };
        let r = install_package(&req);
        assert!(r.success, "{:?}", r.error);
        let mode = std::fs::metadata(r.install_dir.join("run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert!(mode & 0o111 != 0, "可执行位应保留，mode={mode:o}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uninstall_removes_dir() {
        let dir = tmp("unins");
        std::fs::create_dir_all(dir.join("test-pkg/1.0")).unwrap();
        std::fs::write(dir.join("test-pkg/1.0/file.txt"), b"x").unwrap();
        uninstall(&dir, "test-pkg").unwrap();
        assert!(!dir.join("test-pkg").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_swaps_versions() {
        let dir = tmp("rb");
        let pkg = dir.join("pkg");
        std::fs::create_dir_all(pkg.join("2.0")).unwrap();
        std::fs::write(pkg.join("2.0/marker.txt"), b"new").unwrap();
        std::fs::create_dir_all(pkg.join("1.0")).unwrap();
        std::fs::write(pkg.join("1.0/marker.txt"), b"old").unwrap();
        rollback(&dir, "pkg", "2.0", "1.0").unwrap();
        assert_eq!(
            std::fs::read_to_string(pkg.join("2.0/marker.txt")).unwrap(),
            "old"
        );
        assert!(!pkg.join("2.0.bak").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disk_space_check_small_ok_large_fails() {
        // unique() 已代建目录：磁盘空间查询需要路径存在（政策根首跑可能尚未落盘）。
        let dir = hermitix_core::tmp::unique("hermit-disk-space");
        assert!(check_disk_space(&dir, 0).is_ok());
        assert!(check_disk_space(&dir, 1024).is_ok());
        assert!(check_disk_space(&dir, u64::MAX).is_err());
    }

    #[test]
    fn install_empty_zip_fails() {
        let dir = tmp("empty");
        let req = InstallRequest {
            package_id: String::from("empty"),
            version: String::from("0.0.1"),
            release_id: String::from("r0"),
            archive_bytes: vec![],
            format: String::from("zip"),
            managed_dir: dir.clone(),
        };
        let r = install_package(&req);
        assert!(!r.success);
        assert!(r.error.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
