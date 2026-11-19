mod api_client;
mod auth;
mod cache;
mod cli;
mod discovery;
mod library;
mod player;
mod qr;
mod transcode;

#[cfg(feature = "gui")]
mod gui;
#[cfg(feature = "gui")]
mod ui;

fn main() {
    #[cfg(feature = "gui")]
    {
        gui::run();
    }

    #[cfg(not(feature = "gui"))]
    {
        // 无头模式：用于在没有 GTK 的环境下验证与播放链路
        cli::run();
    }
}