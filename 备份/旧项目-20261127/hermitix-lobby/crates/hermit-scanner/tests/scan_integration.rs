//! 扫描器集成测试：walk、增量、去重、性能（10k < 10s）。
use hermit_scanner::{parse_rom_name, scan_directory, ScanOptions};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

#[test]
fn scan_temp_dir_and_increment() {
    let dir = std::env::temp_dir().join(format!("hermit-scan-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Contra (USA).nes"), b"rom1").unwrap();
    std::fs::write(dir.join("Contra (Europe).nes"), b"rom2").unwrap();
    std::fs::write(dir.join("ignore.txt"), b"not rom").unwrap();

    let entries = scan_directory(&dir, &ScanOptions::default(), &AtomicBool::new(false), |_| {});
    assert_eq!(entries.len(), 2, "txt should be filtered out");

    // 增量：无变化重复扫描仍然 2 条（walker 层不做增量，落库层做；此处验证遍历幂等）
    let entries2 = scan_directory(&dir, &ScanOptions::default(), &AtomicBool::new(false), |_| {});
    assert_eq!(entries2.len(), 2);

    // 新增文件后扫描发现
    std::fs::write(dir.join("Sonic (v1.1).md"), b"rom3").unwrap();
    let entries3 = scan_directory(&dir, &ScanOptions::default(), &AtomicBool::new(false), |_| {});
    assert_eq!(entries3.len(), 3);

    // 去重归并：两个 Contra 归并为同一 normalized_title
    let titles: std::collections::HashSet<String> = entries3
        .iter()
        .map(|e| {
            let stem = e.path.file_stem().unwrap().to_string_lossy().to_string();
            parse_rom_name(&stem).normalized_title
        })
        .collect();
    assert_eq!(titles.len(), 2, "two Contra variants should merge to one title");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scan_10k_files_under_10s() {
    let dir = std::env::temp_dir().join(format!("hermit-scan-perf-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("nested")).unwrap();
    for i in 0..10000u32 {
        let sub = if i % 2 == 0 { dir.clone() } else { dir.join("nested") };
        std::fs::write(sub.join(format!("Game {} (USA) {:05}.nes", i % 100, i)), vec![0u8; 16]).unwrap();
    }
    let start = Instant::now();
    let entries = scan_directory(&dir, &ScanOptions::default(), &AtomicBool::new(false), |_| {});
    let elapsed = start.elapsed();
    assert_eq!(entries.len(), 10000);
    assert!(elapsed.as_secs() < 10, "scan took {:?}", elapsed);
    let _ = std::fs::remove_dir_all(&dir);
}
