//! 播放页：把 mpv 外部进程包装为界面可触发的播放控制器。

use crate::player::Player;

pub struct PlayerPage {
    player: Player,
}

impl Default for PlayerPage {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerPage {
    pub fn new() -> Self {
        Self {
            player: Player::new(),
        }
    }

    /// 用 mpv 播放播放地址（预签名直链或服务端 Range 代理）
    pub fn play(&mut self, url: &str, auth: Option<&str>, start: Option<f64>, title: &str) -> std::io::Result<()> {
        self.player.play(url, auth, start, title)
    }

#[allow(dead_code)]
    pub fn is_running(&mut self) -> bool {
        self.player.is_running()
    }

#[allow(dead_code)]
    pub fn stop(&mut self) {
        self.player.stop();
        self.player.stop();
    }

    /// 当前播放位置 (位置秒, 总时长秒)；刚起播/未解码时 None
    pub fn position(&self) -> Option<(f64, f64)> {
        self.player.position()
    }
}
