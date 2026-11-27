//! 游玩统计窗口：总数/总时长/Top 游戏/近 7 天（本地数据，无网络）。
use gtk::prelude::*;
use libadwaita as adw;

/// 时长人类可读：≥1h 显示小时，否则分钟。
fn fmt_dur(secs: i64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    if h > 0 {
        format!("{h} 小时 {m} 分")
    } else {
        format!("{m} 分钟")
    }
}

/// 按最大值缩放条形长度（1..=20；最大值为 0 时返回 0）。
fn bar_len(value: i64, max: i64) -> usize {
    if max <= 0 {
        return 0;
    }
    ((value as f64 / max as f64) * 20.0).round() as usize
}

/// 打开统计窗口：异步加载后填充。
pub fn open_stats(parent: &adw::ApplicationWindow, db: &Option<crate::db_actor::DbActor>) {
    let win = adw::Window::builder()
        .title("游玩统计")
        .transient_for(parent)
        .modal(true)
        .default_width(460)
        .default_height(480)
        .build();
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_margin_top(16);
    list.set_margin_bottom(16);
    list.set_margin_start(16);
    list.set_margin_end(16);
    let loading = gtk::Label::new(Some("统计中…"));
    loading.set_margin_top(24);
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    box_.append(&loading);
    win.set_child(Some(&box_));

    let db_c = db.clone();
    let (tx, rx) = std::sync::mpsc::channel::<hermit_db::games_ui::PlaytimeStats>();
    std::thread::spawn(move || {
        if let Some(d) = db_c.as_ref() {
            let _ = tx.send(d.playtime_stats());
        }
    });
    glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
        match rx.try_recv() {
            Ok(st) => {
                // 汇总
                let summary = gtk::Box::new(gtk::Orientation::Vertical, 4);
                summary.set_margin_top(12);
                summary.set_margin_bottom(12);
                let t1 = gtk::Label::new(Some(&format!("游戏总数：{} 款", st.total_games)));
                t1.set_halign(gtk::Align::Start);
                let t2 = gtk::Label::new(Some(&format!("总游玩时长：{}", fmt_dur(st.total_secs))));
                t2.set_halign(gtk::Align::Start);
                let t3 = gtk::Label::new(Some(&format!("游玩会话：{} 次", st.sessions)));
                t3.set_halign(gtk::Align::Start);
                summary.append(&t1);
                summary.append(&t2);
                summary.append(&t3);
                list.append(&summary);

                // Top 游戏
                if !st.top.is_empty() {
                    let header = gtk::Label::new(Some("最常玩 Top 5"));
                    header.add_css_class("heading");
                    header.set_halign(gtk::Align::Start);
                    header.set_margin_top(16);
                    list.append(&header);
                    let max = st.top.iter().map(|(_, s)| *s).max().unwrap_or(0);
                    for (i, (title, secs)) in st.top.iter().enumerate() {
                        let row = gtk::Label::new(Some(&format!("{}. {} · {}", i + 1, title, fmt_dur(*secs))));
                        row.set_halign(gtk::Align::Start);
                        row.set_margin_top(4);
                        list.append(&row);
                        let _ = max;
                    }
                }

                // 近 7 天
                if !st.recent_days.is_empty() {
                    let header = gtk::Label::new(Some("近 7 天"));
                    header.add_css_class("heading");
                    header.set_halign(gtk::Align::Start);
                    header.set_margin_top(16);
                    list.append(&header);
                    let max = st.recent_days.iter().map(|(_, s)| *s).max().unwrap_or(0);
                    for (day, secs) in &st.recent_days {
                        let n = bar_len(*secs, max);
                        let bar: String = "\u{2588}".repeat(n);
                        let row = gtk::Label::new(Some(&format!("{day} {bar} {}", fmt_dur(*secs))));
                        row.set_halign(gtk::Align::Start);
                        row.set_margin_top(2);
                        list.append(&row);
                    }
                }

                if st.top.is_empty() && st.recent_days.is_empty() {
                    let empty = gtk::Label::new(Some("还没有游玩记录，去启动一款游戏吧"));
                    empty.set_margin_top(16);
                    list.append(&empty);
                }

                box_.remove(&loading);
                let scroll = gtk::ScrolledWindow::builder()
                    .child(&list)
                    .vexpand(true)
                    .build();
                box_.append(&scroll);
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });

    win.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fmt_dur_hours_and_minutes() {
        assert_eq!(fmt_dur(0), "0 分钟");
        assert_eq!(fmt_dur(1800), "30 分钟");
        assert_eq!(fmt_dur(3900), "1 小时 5 分");
    }

    #[test]
    fn bar_len_scales_and_floors() {
        assert_eq!(bar_len(0, 0), 0, "最大值为 0 不出条");
        assert_eq!(bar_len(10, 10), 20);
        assert_eq!(bar_len(5, 10), 10);
        assert_eq!(bar_len(1, 1000), 0, "极小值向下取整为 0");
    }
}