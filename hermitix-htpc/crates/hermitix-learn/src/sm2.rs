//! sm2（M5-c，LRN-13）：SM-2 简化版调度算法本体——**纯函数零 IO**。
//!
//! 金样锚 = 服务端 `Sm2.java`（hermitix-htpc-server/plugins/learn/src/main/java/
//! com/bb_docs/hermitix/learn/service/Sm2.java:24-49）逐分支 1:1 复刻，口径一致才可互备：
//! - 常量：EASE_INIT=250 / EASE_MIN=130 / EASE_MAX=350 / FIRST_INTERVAL=1。
//! - grade 0=忘记：ease=max(130, ease-20)，interval=1。
//! - grade 1=困难：ease=max(130, ease-5)，interval=max(1, round(cur<=0 ? 1 : cur*1.2))。
//! - grade 2=正确：ease 不动，interval=cur<=0 ? 1 : max(1, round(cur*ease/100.0))。
//! - grade 3=简单：ease=min(350, ease+15)（**先行更新**，interval 用新 ease），
//!   interval=cur<=0 ? FIRST_INTERVAL+1 : max(1, round(cur*ease/100.0*1.3))。
//! - due_at = now + interval 天；grade>3 → Err（禁静默吞掉）。
//!
//! 取整口径：Java `Math.round`=half-up，Rust `f64::round`=half-away-from-zero，
//! 金样全为正数两者等价（半边界实证：45.5→46、6.5→7——45.5 与 6.5 均为 f64 精确
//! 可表示，正数域两种语义同值；34.45→34、9.425→9 等非边界格远离 .5 无歧义）。
//! 输入 ease 不做额外钳制（Java 同）：只钳输出，130/350 下限上限由 grade 0/3 分支保证。
//!
//! 权威位（v1.1 终签）：本模块计算结果 = **离线缓存排期**（评级即时生效、UI 零等待）；
//! learn.db 是缓存镜像非权威；重连后服务端 recompute 终态覆盖本地收敛校准。
//!
//! 验收（LRN-13）：grade 后 interval/due 重算与 Sm2.java 口径一致（单测对照 4×3 全组合）。

use chrono::{DateTime, Duration, Utc};
use std::fmt;

/// SM-2 常量组（Sm2.java:13-16 逐字对应；ease 为整型百分值×100，250=2.50）。
pub const EASE_INIT: i64 = 250;
/// ease 下限（grade 0/1 的 max() 兜底）。
pub const EASE_MIN: i64 = 130;
/// ease 上限（grade 3 的 min() 兜底）。
pub const EASE_MAX: i64 = 350;
/// 首次 interval 天数（grade 0 直接给 1，grade 3 首评给 2）。
pub const FIRST_INTERVAL: i64 = 1;

/// grade 合法域（Sm2.java switch 只认 0..3；其余 default 抛错）。
pub const GRADE_MIN: i64 = 0;
pub const GRADE_MAX: i64 = 3;

/// 评级越界（Java `IllegalArgumentException("grade 须为 0~3: " + grade)` 同义；
/// 上层（review 双写链）只做透传转译，禁静默吞掉 → Err 显式拒绝）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sm2Error {
    /// grade 不在 0..3（负数同样非法——Java default 分支语义）。
    InvalidGrade(i64),
}

impl fmt::Display for Sm2Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Sm2Error::InvalidGrade(g) => write!(f, "grade 须为 0~3: {g}"),
        }
    }
}

impl std::error::Error for Sm2Error {}

/// 调度结果（Java `Sm2.Schedule{ease, intervalDays, dueAt}` 同构）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Schedule {
    pub ease: i64,
    pub interval_days: i64,
    /// due_at = now + interval 天（调用方落库时序列化为 ISO 串）。
    pub due_at: DateTime<Utc>,
}

/// SM-2 简化版下一档调度（Sm2.java:24-49 逐分支 1:1 复刻；纯函数，零 IO）。
///
/// - `current_ease`/`current_interval_days`：卡上当前调度态（整型百分值×100）。
/// - `grade`：0=忘记 / 1=困难 / 2=正确 / 3=简单；越界 → `Sm2Error::InvalidGrade`。
/// - `now`：当前时刻注入（保证单测确定性；生产侧传 `Utc::now()`）。
///
/// 浮点口径：中间乘除顺序与 Java 表达式逐字一致（同一条 `cur * ease / 100.0 * k`
/// 从左到右），取整用 `f64::round`（half-away-from-zero；金样全正数与 Java
/// `Math.round` half-up 等价，见模块 doc 头）。
pub fn next(
    current_ease: i64,
    current_interval_days: i64,
    grade: i64,
    now: DateTime<Utc>,
) -> Result<Schedule, Sm2Error> {
    let mut ease = current_ease;
    let ease_f = ease as f64;
    let interval: i64 = match grade {
        0 => {
            ease = (ease - 20).max(EASE_MIN);
            FIRST_INTERVAL
        }
        1 => {
            ease = (ease - 5).max(EASE_MIN);
            let raw = if current_interval_days <= 0 {
                FIRST_INTERVAL as f64
            } else {
                current_interval_days as f64 * 1.2
            };
            (raw.round() as i64).max(1)
        }
        2 => {
            if current_interval_days <= 0 {
                FIRST_INTERVAL
            } else {
                (current_interval_days as f64 * ease_f / 100.0)
                    .round()
                    .max(1.0) as i64
            }
        }
        3 => {
            // ease 先行更新（min 上限 350），interval 用新 ease 计算（Java 同序）。
            ease = (ease + 15).min(EASE_MAX);
            let new_ease_f = ease as f64;
            if current_interval_days <= 0 {
                FIRST_INTERVAL + 1
            } else {
                (current_interval_days as f64 * new_ease_f / 100.0 * 1.3)
                    .round()
                    .max(1.0) as i64
            }
        }
        other => return Err(Sm2Error::InvalidGrade(other)),
    };
    Ok(Schedule {
        ease,
        interval_days: interval,
        due_at: now + Duration::days(interval),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 固定 now（单测确定性；due_at 逐格断言 now + interval 天）。
    fn fixed_now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-29T10:00:00.000Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    /// 4×3 金样全组合（12 格逐格断言 ease/interval；due_at 由固定 now 派生抽查）。
    ///
    /// 机校口径：按 Sm2.java 分支语义逐格计算——
    /// - g3 interval 用**先行更新后的新 ease**（Java case 3 先改 ease 再算 interval，
    ///   本模块 doc 头同义）：(250,10)→g3 = round(10×265/100×1.3)=round(34.45)=34；
    ///   (130,5)→g3 = round(5×145/100×1.3)=round(9.425)=9（doc 头实证格）。
    #[test]
    fn golden_grid_4x3_full_combinations() {
        let now = fixed_now();
        // (输入 ease, 输入 interval) × grade → (输出 ease, 输出 interval)
        let cases: [(i64, i64); 3] = [(250, 0), (250, 10), (130, 5)];
        let expected: [[(i64, i64); 4]; 3] = [
            // 首评 (250,0)：忘记 (230,1)｜困难 (245,1)｜正确 (250,1)｜简单 (265,2)
            [(230, 1), (245, 1), (250, 1), (265, 2)],
            // (250,10)：g1 round(12.0)=12｜g2 round(25.0)=25｜g3 round(34.45)=34（新 ease 265）
            [(230, 1), (245, 12), (250, 25), (265, 34)],
            // 下限 (130,5)：g1 round(6.0)=6｜g2 round(6.5)=7（half-up）｜g3 round(9.425)=9
            [(130, 1), (130, 6), (130, 7), (145, 9)],
        ];
        for (row, (ease_in, interval_in)) in cases.iter().enumerate() {
            for grade in 0..=3i64 {
                let s = next(*ease_in, *interval_in, grade, now).expect("合法 grade");
                let (want_ease, want_interval) = expected[row][grade as usize];
                assert_eq!(
                    (s.ease, s.interval_days),
                    (want_ease, want_interval),
                    "金样漂移: 输入({ease_in},{interval_in}) grade={grade}"
                );
                // due_at = now + interval 天（逐格派生断言）。
                assert_eq!(s.due_at, now + Duration::days(want_interval));
            }
        }
    }

    /// ease 上限 350 不击穿：(350,10) g3 → ease=350（min 兜底），interval=round(45.5)=46。
    #[test]
    fn grade3_ease_cap_350_does_not_break() {
        let now = fixed_now();
        let s = next(350, 10, 3, now).expect("g3");
        assert_eq!((s.ease, s.interval_days), (350, 46));
        assert_eq!(s.due_at, now + Duration::days(46));
        // 连续 g3 也稳定在上限（不累积溢出）。
        let s2 = next(350, 46, 3, now).expect("g3 again");
        assert_eq!(s2.ease, 350);
        assert_eq!(s2.interval_days, 209); // round(46×350/100×1.3)=round(209.3)=209
        assert_eq!(s2.due_at, now + Duration::days(s2.interval_days));
    }

    /// g3 interval 用新 ease 的实证（(130,5)→9 即 5×145/100×1.3=9.425→9）。
    #[test]
    fn grade3_interval_uses_updated_ease() {
        let now = fixed_now();
        let s = next(130, 5, 3, now).expect("g3");
        assert_eq!((s.ease, s.interval_days), (145, 9));
        // 反证：若误用旧 ease(130) 会得 round(5×130/100×1.3)=round(8.45)=8 → 金样不允许。
        assert_ne!(s.interval_days, 8);
    }

    /// grade 越界显式 Err（4 与负数均拒；禁静默吞掉）。
    #[test]
    fn invalid_grade_returns_err_not_silent() {
        let now = fixed_now();
        assert_eq!(
            next(250, 10, 4, now),
            Err(Sm2Error::InvalidGrade(4)),
            "grade=4 → Err"
        );
        assert_eq!(
            next(250, 10, 99, now),
            Err(Sm2Error::InvalidGrade(99)),
            "grade=99 → Err"
        );
        assert_eq!(
            next(250, 10, -1, now),
            Err(Sm2Error::InvalidGrade(-1)),
            "负 grade 同 default 分支语义 → Err"
        );
        assert_eq!(Sm2Error::InvalidGrade(4).to_string(), "grade 须为 0~3: 4");
    }

    /// half-up 口径实证：x.5 边界（6.5→7 / 7.5→8 / 32.5→33 同 Java Math.round）。
    #[test]
    fn rounding_half_up_matches_java_math_round() {
        let now = fixed_now();
        // (130,5) g2 = round(6.5)=7（half-up；banker's 会给 6）。
        assert_eq!(next(130, 5, 2, now).unwrap().interval_days, 7);
        // (250,3) g2 = round(7.5)=8（half-up；banker's 会给 8 也对，取与 Java 一致的上舍入）。
        assert_eq!(next(250, 3, 2, now).unwrap().interval_days, 8);
        // (250,1) g3：新 ease 265 → round(1×265/100×1.3)=round(3.445)=3。
        assert_eq!((next(250, 1, 3, now).unwrap().interval_days), 3);
        // (130,1) g1 = round(1.2)=1。
        assert_eq!(next(130, 1, 1, now).unwrap().interval_days, 1);
    }

    /// 输入 ease 不额外钳制、只钳输出（Java 同）：g2 不动 ease；
    /// g0 只保下限 130，g3 只保上限 350。
    #[test]
    fn ease_clamp_only_on_output_like_java() {
        let now = fixed_now();
        // g2 不动 ease：输入 100（低于下限）原样输出（DB CHECK 拦截落库，算法层不代管）。
        let s = next(100, 4, 2, now).unwrap();
        assert_eq!(s.ease, 100);
        assert_eq!(s.interval_days, 4); // round(4×100/100)=4
                                        // g0 下限保底：输入 131 → max(130,111)=130。
        assert_eq!(next(131, 7, 0, now).unwrap().ease, 130);
        // g0 无上限钳制语义（max 只保下限）。
        assert_eq!(next(400, 7, 0, now).unwrap().ease, 380);
        // g3 上限：输入 340 → min(350,355)=350。
        let g3 = next(340, 5, 3, now).unwrap();
        assert_eq!(g3.ease, 350);
        assert_eq!(g3.interval_days, 23); // round(5×350/100×1.3)=round(22.75)=23
    }

    /// 常量与初值口径（Sm2.java 同族；建卡初值 ease=250/interval=0）。
    #[test]
    fn constants_match_java() {
        assert_eq!(
            (EASE_INIT, EASE_MIN, EASE_MAX, FIRST_INTERVAL),
            (250, 130, 350, 1)
        );
        assert_eq!((GRADE_MIN, GRADE_MAX), (0, 3));
    }
}
