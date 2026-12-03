//! 家长控制设置区（Q9-b：05 §6.7 设置中心八类 Section 之「家长控制」）。
//!
//! 契约口径（00 §B.1 Q9 终签 2026-11-27 / 05 §6.7「需 PIN 进入」）：
//! - 四键（总开关/每日限额/周末时段起止）绑定 core `ParentalPrefs`：读
//!   `Config::parental_policy()`（段显式优先、缺席回落 `q9_policy()` 终签默认策略），
//!   写 `ConfigStore::save_parental_prefs`（整节重写 + 原子落盘，口径同服务端地址）；
//! - 进入需 PIN（05 §6.7）：本批只落「锁定/解锁」状态机与 PIN 入口行，**校验回调
//!   由 app 注入且本批显式失败**（服务端 argon2id 校验随账号管理/COM-12 批次接入，
//!   05 §10 #15）——禁 UI 内自造 PIN 校验或假解锁；
//! - 解锁态仅进程内有效（不持久化）：重进设置页即回锁定，防误触改策略；
//! - 首进引导：段未显式配置时入口行呈现终签默认策略摘要（Q9-a 交接 §5「展示当前
//!   生效值」口径），默认值单一事实源 = core `q9_policy()`，UI 不另备一份。

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use hermitix_core::config::ParentalPrefs;

/// 每日限额旋钮包络：UI 上限 1440=当日总分钟数（超出无业务意义）；
/// 值域语义（0=不限制/禁用等）与强制执行为 COM-12 批次，本层不做 0 值特判。
const DAILY_LIMIT_MAX: u32 = 1440;
const DAILY_LIMIT_STEP: f64 = 5.0;
const DAILY_LIMIT_PAGE: f64 = 30.0;
/// 周末时段旋钮包络：当日分钟数 0..=1439，15 分钟粒度——与 core
/// `parse_minutes_field` 结构性校验同口径（00 §B.1：600=10:00/1260=21:00）。
const MINUTES_MAX: u16 = 1439;
const MINUTES_STEP: f64 = 15.0;
const MINUTES_PAGE: f64 = 60.0;

/// 保存回调（app 注入，落 `ConfigStore::save_parental_prefs`）。
pub type SaveParentalFn = Rc<dyn Fn(ParentalPrefs) -> Result<(), String>>;
/// PIN 校验回调（app 注入；Q9-b 批次未接线——服务端 argon2id 随账号管理批次，
/// 见 05 §10 #15「PIN 校验 P0 走服务端」）。
pub type VerifyPinFn = Rc<dyn Fn(&str) -> Result<(), String>>;

/// 家长控制区块上下文（app 组装层注入；UI 只做呈现与回写，不持有配置存储）。
///
/// Clone 供 `connect_*` 型闭包重复消费（句柄均为 Rc 克隆，零深拷贝成本）。
#[derive(Clone)]
pub struct ParentalSettingsContext {
    /// 生效策略（`Config::parental_policy()` 快照：段显式优先，缺席回落终签默认）。
    pub policy: ParentalPrefs,
    /// `[parental]` 段是否显式配置过（false=首进引导态，展示终签默认策略来源）。
    pub explicit: bool,
    pub on_save: SaveParentalFn,
    pub on_verify_pin: VerifyPinFn,
}

/// 当日分钟数 → 「HH:MM」展示（纯函数；二段零填充，UI 与副标题同一口径）。
pub fn format_minutes(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// 每日限额副标题（纯函数）：≥60 分钟折算小时；0 值不给业务语义（COM-12 裁）。
pub fn daily_limit_subtitle(minutes: u32) -> String {
    match minutes {
        0 => "0 分钟".to_string(),
        m if m % 60 == 0 => format!("{m} 分钟（{} 小时）", m / 60),
        m if m < 60 => format!("{m} 分钟"),
        m => format!("{m} 分钟（{} 小时 {} 分钟）", m / 60, m % 60),
    }
}

/// 周末时段副标题（纯函数）：起止双时刻 + 生效范围说明。
pub fn window_subtitle(start: u16, end: u16) -> String {
    format!(
        "{} – {}（周末生效）",
        format_minutes(start),
        format_minutes(end)
    )
}

/// PIN 客户端输入校验（05 §10 #15「4~6 位」；与服务端校验解耦，此处只兜底长度/字符）。
pub fn validate_pin(pin: &str) -> Result<(), String> {
    let trimmed = pin.trim();
    if trimmed.is_empty() {
        return Err("PIN 不能为空".to_string());
    }
    if !trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        return Err("PIN 只能含数字".to_string());
    }
    if !(4..=6).contains(&trimmed.chars().count()) {
        return Err("PIN 须为 4-6 位".to_string());
    }
    Ok(())
}

/// 四键旋钮值（UI 层与 `ParentalPrefs` 同构，纯数据零行为）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParentalKnobs {
    pub enabled: bool,
    pub daily_limit_minutes: u32,
    pub weekend_start_minutes: u16,
    pub weekend_end_minutes: u16,
}

impl From<ParentalPrefs> for ParentalKnobs {
    fn from(prefs: ParentalPrefs) -> Self {
        Self {
            enabled: prefs.enabled,
            daily_limit_minutes: prefs.daily_limit_minutes,
            weekend_start_minutes: prefs.weekend_start_minutes,
            weekend_end_minutes: prefs.weekend_end_minutes,
        }
    }
}

impl From<ParentalKnobs> for ParentalPrefs {
    fn from(knobs: ParentalKnobs) -> Self {
        Self {
            enabled: knobs.enabled,
            daily_limit_minutes: knobs.daily_limit_minutes,
            weekend_start_minutes: knobs.weekend_start_minutes,
            weekend_end_minutes: knobs.weekend_end_minutes,
        }
    }
}

/// 家长控制区块状态机（纯逻辑零 GTK；widget 层只做信号接线与呈现）。
#[derive(Debug, Clone)]
pub struct ParentalSection {
    knobs: ParentalKnobs,
    explicit: bool,
    unlocked: bool,
    feedback: String,
}

impl ParentalSection {
    pub fn new(policy: ParentalPrefs, explicit: bool) -> Self {
        Self {
            knobs: policy.into(),
            explicit,
            unlocked: false,
            feedback: String::new(),
        }
    }

    pub fn unlocked(&self) -> bool {
        self.unlocked
    }

    pub fn feedback(&self) -> &str {
        &self.feedback
    }

    pub fn prefs(&self) -> ParentalPrefs {
        self.knobs.into()
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.knobs.enabled = enabled;
    }

    pub fn set_daily_limit(&mut self, minutes: u32) {
        self.knobs.daily_limit_minutes = minutes;
    }

    pub fn set_weekend_start(&mut self, minutes: u16) {
        self.knobs.weekend_start_minutes = minutes;
    }

    pub fn set_weekend_end(&mut self, minutes: u16) {
        self.knobs.weekend_end_minutes = minutes;
    }

    /// PIN 进入尝试（05 §6.7「需 PIN 进入」）：Ok=解锁（会话态）；
    /// Err=保持锁定并把失败原因落到反馈行——显式失败，禁假解锁。
    pub fn attempt_unlock(&mut self, verify: &VerifyPinFn, pin: &str) -> Result<(), String> {
        match verify(pin) {
            Ok(()) => {
                self.unlocked = true;
                self.feedback =
                    "已解锁（本次会话有效）：四键可改，保存后写入当前 Profile".to_string();
                Ok(())
            }
            Err(error) => {
                self.unlocked = false;
                self.feedback = format!("PIN 校验失败：{error}");
                Err(error)
            }
        }
    }

    /// 重新锁定（会话态收口；knobs 保留，下次解锁仍从此值起改）。
    pub fn lock(&mut self) {
        self.unlocked = false;
        self.feedback = "已重新锁定（解锁态不持久化）".to_string();
    }

    /// 保存：四键一次性装配 → 回调；成功后 explicit 推进（段即被显式写过）。
    pub fn save(&mut self, save: &SaveParentalFn) -> Result<(), String> {
        let prefs = self.knobs.into();
        match save(prefs) {
            Ok(()) => {
                self.explicit = true;
                self.feedback = "已保存到当前 Profile（[parental] 段四键已重写）".to_string();
                Ok(())
            }
            Err(error) => {
                self.feedback = format!("保存失败：{error}");
                Err(error)
            }
        }
    }

    /// 入口行副标题：锁定=首进引导/需 PIN 摘要；解锁=当前生效四键摘要。
    /// 值全部来自当前 knobs（真机未显式配置时=q9_policy 终签默认，无 UI 硬编码）。
    pub fn entry_subtitle(&self) -> String {
        let knobs_text = format!(
            "{} · 每日限额 {} · 周末时段 {}",
            if self.knobs.enabled {
                "已启用"
            } else {
                "已关闭"
            },
            daily_limit_subtitle(self.knobs.daily_limit_minutes),
            window_subtitle(
                self.knobs.weekend_start_minutes,
                self.knobs.weekend_end_minutes
            ),
        );
        if self.unlocked {
            format!("已解锁（本次会话）· {knobs_text}")
        } else if !self.explicit {
            format!("首次进入 · {knobs_text}（终签默认策略，保存后写入 [parental] 段）")
        } else {
            format!("需 PIN 进入 · {knobs_text}")
        }
    }
}

/// 旋钮值浮点 → 无符号分钟（取整 + 钳制包络；与 adjustment 区间一致）。
fn minutes_from_value(value: f64, max: u32) -> u32 {
    value.round().clamp(0.0, max as f64) as u32
}

/// 家长控制设置区（Q9-b：设置页内嵌区块；框 + adw 行族，随设置页入栈）。
///
/// Clone 为指针级克隆（GTK 封装类型语义），供壳层持有与冒烟驱动。
#[derive(Clone)]
pub struct ParentalSettingsPage {
    /// 区块根（入设置页分区序列）。
    pub page: gtk4::Box,
    section: Rc<RefCell<ParentalSection>>,
    pin_row: adw::PasswordEntryRow,
    enabled_row: adw::SwitchRow,
    daily_row: adw::SpinRow,
    start_row: adw::SpinRow,
    end_row: adw::SpinRow,
    unlock_button: gtk4::Button,
    save_button: gtk4::Button,
    relock_button: gtk4::Button,
}

impl ParentalSettingsPage {
    pub fn build(context: &ParentalSettingsContext) -> Self {
        let page = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        page.add_css_class("hermitix-parental-page");

        let group = adw::PreferencesGroup::builder()
            .title("家长控制")
            .description(
                "总开关、每日限额与周末时段，保存到当前 Profile（[parental] 段）；进入需 PIN。到点锁定与 PIN 校验随账号管理批次接入",
            )
            .build();

        let section = Rc::new(RefCell::new(ParentalSection::new(
            context.policy,
            context.explicit,
        )));

        // —— 常驻入口行：策略摘要（锁定=首进引导/需 PIN；解锁=当前生效四键）——
        let entry_row = adw::ActionRow::builder().title("家长控制策略").build();
        let unlock_button = gtk4::Button::with_label("输入 PIN 进入");
        unlock_button.add_css_class("hermitix-btn-ghost");
        entry_row.add_suffix(&unlock_button);

        // —— 锁定态：PIN 输入行（明文不落盘；校验经 app 注入回调，Enter 同效）——
        let pin_row = adw::PasswordEntryRow::builder().title("家长 PIN").build();

        // —— 解锁态四键行（初值=生效策略；值变更只入状态机，保存才落盘）——
        let enabled_row = adw::SwitchRow::builder()
            .title("家长控制总开关")
            .subtitle("关闭时不做任何限制；策略值仍会保存")
            .build();
        enabled_row.set_active(context.policy.enabled);

        let daily_adjustment = gtk4::Adjustment::new(
            context.policy.daily_limit_minutes as f64,
            0.0,
            DAILY_LIMIT_MAX as f64,
            DAILY_LIMIT_STEP,
            DAILY_LIMIT_PAGE,
            0.0,
        );
        let daily_row = adw::SpinRow::builder()
            .title("每日限额")
            .subtitle(daily_limit_subtitle(context.policy.daily_limit_minutes))
            .adjustment(&daily_adjustment)
            .build();

        let start_adjustment = gtk4::Adjustment::new(
            context.policy.weekend_start_minutes as f64,
            0.0,
            MINUTES_MAX as f64,
            MINUTES_STEP,
            MINUTES_PAGE,
            0.0,
        );
        let start_row = adw::SpinRow::builder()
            .title("周末时段开始")
            .subtitle(format!(
                "开始时间 {}（当日分钟数）",
                format_minutes(context.policy.weekend_start_minutes)
            ))
            .adjustment(&start_adjustment)
            .build();

        let end_adjustment = gtk4::Adjustment::new(
            context.policy.weekend_end_minutes as f64,
            0.0,
            MINUTES_MAX as f64,
            MINUTES_STEP,
            MINUTES_PAGE,
            0.0,
        );
        let end_row = adw::SpinRow::builder()
            .title("周末时段结束")
            .subtitle(format!(
                "结束时间 {}（当日分钟数）",
                format_minutes(context.policy.weekend_end_minutes)
            ))
            .adjustment(&end_adjustment)
            .build();

        // —— 解锁态操作行：保存（主动作）/ 重新锁定 ——
        let actions_row = adw::ActionRow::builder().title("操作").build();
        let save_button = gtk4::Button::with_label("保存策略");
        save_button.add_css_class("hermitix-btn");
        let relock_button = gtk4::Button::with_label("重新锁定");
        relock_button.add_css_class("hermitix-btn-ghost");
        let action_buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        action_buttons.set_valign(gtk4::Align::Center);
        action_buttons.append(&save_button);
        action_buttons.append(&relock_button);
        actions_row.add_suffix(&action_buttons);

        // —— 反馈行（校验/保存/锁定结果的唯一可见反馈；空=隐藏）——
        let status_row = adw::ActionRow::builder().title("状态").build();

        group.add(&entry_row);
        group.add(&pin_row);
        group.add(&enabled_row);
        group.add(&daily_row);
        group.add(&start_row);
        group.add(&end_row);
        group.add(&actions_row);
        group.add(&status_row);
        page.append(&group);

        // —— 视图刷新（锁定/解锁双态唯一收口；禁各处直接改可见性）——
        let refresh = {
            let section = section.clone();
            let entry_row = entry_row.clone();
            let pin_row = pin_row.clone();
            let unlock_button = unlock_button.clone();
            let enabled_row = enabled_row.clone();
            let daily_row = daily_row.clone();
            let start_row = start_row.clone();
            let end_row = end_row.clone();
            let actions_row = actions_row.clone();
            let status_row = status_row.clone();
            Rc::new(move || {
                let state = section.borrow();
                entry_row.set_subtitle(&state.entry_subtitle());
                let unlocked = state.unlocked();
                pin_row.set_visible(!unlocked);
                unlock_button.set_visible(!unlocked);
                enabled_row.set_visible(unlocked);
                daily_row.set_visible(unlocked);
                start_row.set_visible(unlocked);
                end_row.set_visible(unlocked);
                actions_row.set_visible(unlocked);
                if unlocked {
                    let knobs = state.knobs;
                    daily_row.set_subtitle(&daily_limit_subtitle(knobs.daily_limit_minutes));
                    start_row.set_subtitle(&format!(
                        "开始时间 {}（当日分钟数）",
                        format_minutes(knobs.weekend_start_minutes)
                    ));
                    end_row.set_subtitle(&format!(
                        "结束时间 {}（当日分钟数）",
                        format_minutes(knobs.weekend_end_minutes)
                    ));
                }
                status_row.set_subtitle(state.feedback());
                status_row.set_visible(!state.feedback().is_empty());
            }) as Rc<dyn Fn()>
        };
        refresh();

        // —— 解锁尝试：按钮 + PIN 行 Enter 共用同一收敛函数 ——
        fn attempt_unlock(
            section: &Rc<RefCell<ParentalSection>>,
            verify: &VerifyPinFn,
            pin: &str,
            refresh: &Rc<dyn Fn()>,
        ) {
            if let Err(error) = validate_pin(pin) {
                section.borrow_mut().feedback = error;
                refresh();
                return;
            }
            let _ = section.borrow_mut().attempt_unlock(verify, pin);
            refresh();
        }

        let verify = context.on_verify_pin.clone();
        let section_for_unlock = section.clone();
        let pin_for_unlock = pin_row.clone();
        let refresh_for_unlock = refresh.clone();
        unlock_button.connect_clicked(move |_| {
            let pin = pin_for_unlock.text().to_string();
            attempt_unlock(&section_for_unlock, &verify, &pin, &refresh_for_unlock);
        });
        let verify_for_apply = context.on_verify_pin.clone();
        let section_for_apply = section.clone();
        let pin_for_apply = pin_row.clone();
        let refresh_for_apply = refresh.clone();
        pin_row.connect_apply(move |_| {
            let pin = pin_for_apply.text().to_string();
            attempt_unlock(
                &section_for_apply,
                &verify_for_apply,
                &pin,
                &refresh_for_apply,
            );
        });

        // —— 四键信号：只入状态机，不落盘（保存才写）——
        let section_for_switch = section.clone();
        let refresh_for_switch = refresh.clone();
        enabled_row.connect_active_notify(move |row| {
            section_for_switch.borrow_mut().set_enabled(row.is_active());
            refresh_for_switch();
        });

        let section_for_daily = section.clone();
        let refresh_for_daily = refresh.clone();
        daily_row.connect_changed(move |row| {
            let minutes = minutes_from_value(row.value(), DAILY_LIMIT_MAX);
            section_for_daily.borrow_mut().set_daily_limit(minutes);
            refresh_for_daily();
        });

        let section_for_start = section.clone();
        let refresh_for_start = refresh.clone();
        start_row.connect_changed(move |row| {
            let minutes = minutes_from_value(row.value(), MINUTES_MAX as u32) as u16;
            section_for_start.borrow_mut().set_weekend_start(minutes);
            refresh_for_start();
        });

        let section_for_end = section.clone();
        let refresh_for_end = refresh.clone();
        end_row.connect_changed(move |row| {
            let minutes = minutes_from_value(row.value(), MINUTES_MAX as u32) as u16;
            section_for_end.borrow_mut().set_weekend_end(minutes);
            refresh_for_end();
        });

        // —— 保存 / 重新锁定 ——
        let save = context.on_save.clone();
        let section_for_save = section.clone();
        let refresh_for_save = refresh.clone();
        save_button.connect_clicked(move |_| {
            let _ = section_for_save.borrow_mut().save(&save);
            refresh_for_save();
        });
        let section_for_lock = section.clone();
        let pin_for_lock = pin_row.clone();
        let refresh_for_lock = refresh.clone();
        relock_button.connect_clicked(move |_| {
            pin_for_lock.set_text("");
            section_for_lock.borrow_mut().lock();
            refresh_for_lock();
        });

        Self {
            page,
            section,
            pin_row,
            enabled_row,
            daily_row,
            start_row,
            end_row,
            unlock_button,
            save_button,
            relock_button,
        }
    }

    /// 冒烟/测试钩子：当前是否处于锁定态（进入设置页默认锁定）。
    pub fn locked(&self) -> bool {
        !self.section.borrow().unlocked()
    }

    /// 冒烟/测试钩子：反馈行当前文本（校验/保存/锁定结果的唯一可见反馈）。
    pub fn feedback_text(&self) -> String {
        self.section.borrow().feedback().to_string()
    }

    /// 冒烟/测试钩子：PIN 行当前文本。
    pub fn pin_text(&self) -> String {
        self.pin_row.text().to_string()
    }

    /// 冒烟/测试钩子：以编程方式填入 PIN（emit 等价真实输入）。
    pub fn set_pin(&self, pin: &str) {
        self.pin_row.set_text(pin);
    }

    /// 冒烟/测试钩子：入口行当前副标题（锁定=首进引导/需 PIN；解锁=生效四键摘要）。
    pub fn entry_subtitle(&self) -> String {
        self.section.borrow().entry_subtitle()
    }

    /// 冒烟/测试钩子：触发「输入 PIN 进入」按钮。
    pub fn activate_unlock(&self) {
        self.unlock_button.emit_clicked();
    }

    /// 冒烟/测试钩子：拨动总开关（经 active_notify 真实信号路径入状态机）。
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled_row.set_active(enabled);
    }

    pub fn enabled(&self) -> bool {
        self.section.borrow().knobs.enabled
    }

    /// 冒烟/测试钩子：拨动每日限额旋钮（经 changed 真实信号路径入状态机）。
    pub fn set_daily_limit(&self, minutes: u32) {
        self.daily_row.set_value(minutes as f64);
    }

    pub fn daily_limit(&self) -> u32 {
        self.section.borrow().knobs.daily_limit_minutes
    }

    /// 冒烟/测试钩子：拨动周末时段起旋钮。
    pub fn set_weekend_start(&self, minutes: u16) {
        self.start_row.set_value(minutes as f64);
    }

    pub fn weekend_start(&self) -> u16 {
        self.section.borrow().knobs.weekend_start_minutes
    }

    /// 冒烟/测试钩子：拨动周末时段止旋钮。
    pub fn set_weekend_end(&self, minutes: u16) {
        self.end_row.set_value(minutes as f64);
    }

    pub fn weekend_end(&self) -> u16 {
        self.section.borrow().knobs.weekend_end_minutes
    }

    /// 冒烟/测试钩子：触发「保存策略」按钮。
    pub fn activate_save(&self) {
        self.save_button.emit_clicked();
    }

    /// 冒烟/测试钩子：触发「重新锁定」按钮。
    pub fn activate_lock(&self) {
        self.relock_button.emit_clicked();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok_verify(_pin: &str) -> Result<(), String> {
        Ok(())
    }

    fn failing_verify(_pin: &str) -> Result<(), String> {
        Err("PIN 校验通道未接线".to_string())
    }

    fn ok_verify_rc() -> VerifyPinFn {
        Rc::new(ok_verify)
    }

    fn failing_verify_rc() -> VerifyPinFn {
        Rc::new(failing_verify)
    }

    fn ok_save_rc() -> SaveParentalFn {
        Rc::new(|_: ParentalPrefs| -> Result<(), String> { Ok(()) })
    }

    fn failing_save_rc() -> SaveParentalFn {
        Rc::new(|_: ParentalPrefs| -> Result<(), String> {
            Err("冒烟注入：配置不可写".to_string())
        })
    }

    #[test]
    fn format_minutes_pads_clock_segments() {
        assert_eq!(format_minutes(0), "00:00");
        assert_eq!(format_minutes(600), "10:00");
        assert_eq!(format_minutes(1260), "21:00");
        assert_eq!(format_minutes(1439), "23:59");
    }

    #[test]
    fn daily_limit_subtitle_folds_hours() {
        assert_eq!(daily_limit_subtitle(0), "0 分钟");
        assert_eq!(daily_limit_subtitle(45), "45 分钟");
        assert_eq!(daily_limit_subtitle(60), "60 分钟（1 小时）");
        assert_eq!(daily_limit_subtitle(90), "90 分钟（1 小时 30 分钟）");
    }

    #[test]
    fn window_subtitle_shows_both_clock_times() {
        assert_eq!(window_subtitle(600, 1260), "10:00 – 21:00（周末生效）");
    }

    #[test]
    fn validate_pin_enforces_length_and_digits() {
        assert!(validate_pin("1234").is_ok());
        assert!(validate_pin("123456").is_ok());
        assert!(validate_pin(" 1234 ").is_ok());
        assert!(validate_pin("123").is_err());
        assert!(validate_pin("1234567").is_err());
        assert!(validate_pin("12a4").is_err());
        assert!(validate_pin("").is_err());
    }

    #[test]
    fn entry_subtitle_carries_first_entry_guidance() {
        let section = ParentalSection::new(ParentalPrefs::q9_policy(), false);
        let subtitle = section.entry_subtitle();
        assert!(subtitle.contains("首次进入"), "{subtitle}");
        assert!(subtitle.contains("60 分钟（1 小时）"), "{subtitle}");
        assert!(subtitle.contains("10:00 – 21:00"), "{subtitle}");
        assert!(subtitle.contains("[parental] 段"), "{subtitle}");
    }

    #[test]
    fn entry_subtitle_distinguishes_configured_and_unlocked() {
        let locked = ParentalSection::new(ParentalPrefs::q9_policy(), true);
        assert!(locked.entry_subtitle().contains("需 PIN 进入"));
        let mut unlocked = ParentalSection::new(ParentalPrefs::q9_policy(), true);
        assert!(unlocked.attempt_unlock(&ok_verify_rc(), "1234").is_ok());
        let subtitle = unlocked.entry_subtitle();
        assert!(subtitle.contains("已解锁"), "{subtitle}");
        assert!(!subtitle.contains("需 PIN 进入"), "{subtitle}");
    }

    #[test]
    fn unlock_failure_keeps_locked_and_reports() {
        let mut section = ParentalSection::new(ParentalPrefs::q9_policy(), true);
        let error = section.attempt_unlock(&failing_verify_rc(), "1234");
        assert!(error.is_err());
        assert!(!section.unlocked());
        assert!(
            section.feedback().contains("PIN 校验失败"),
            "{:?}",
            section.feedback()
        );
    }

    #[test]
    fn knobs_round_trip_through_prefs() {
        let mut section = ParentalSection::new(ParentalPrefs::q9_policy(), false);
        section.set_enabled(true);
        section.set_daily_limit(90);
        section.set_weekend_start(660);
        section.set_weekend_end(1200);
        let prefs = section.prefs();
        assert_eq!(
            prefs,
            ParentalPrefs {
                enabled: true,
                daily_limit_minutes: 90,
                weekend_start_minutes: 660,
                weekend_end_minutes: 1200,
            }
        );
    }

    #[test]
    fn save_success_marks_explicit_and_failure_keeps_pending() {
        let mut section = ParentalSection::new(ParentalPrefs::q9_policy(), false);
        assert!(section.save(&ok_save_rc()).is_ok());
        assert!(section.entry_subtitle().contains("已关闭"));
        assert!(section.feedback().contains("已保存"));

        let mut failed = ParentalSection::new(ParentalPrefs::q9_policy(), false);
        let error = failed.save(&failing_save_rc());
        assert!(error.is_err());
        assert!(failed.feedback().contains("保存失败"));
        assert!(
            failed.entry_subtitle().contains("首次进入"),
            "保存失败不得伪报已显式配置"
        );
    }

    #[test]
    fn lock_keeps_knobs_and_clears_unlocked_state() {
        let mut section = ParentalSection::new(ParentalPrefs::q9_policy(), true);
        assert!(section.attempt_unlock(&ok_verify_rc(), "1234").is_ok());
        section.set_enabled(true);
        section.lock();
        assert!(!section.unlocked());
        assert!(section.prefs().enabled);
        assert!(section.entry_subtitle().contains("需 PIN 进入"));
    }

    #[test]
    fn minutes_from_value_clamps_and_rounds() {
        assert_eq!(minutes_from_value(59.6, 1440), 60);
        assert_eq!(minutes_from_value(-3.0, 1440), 0);
        assert_eq!(minutes_from_value(9999.0, 1439), 1439);
    }
}
