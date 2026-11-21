mod api_client;
mod auth;
mod cache;
mod config;

#[cfg(feature = "gui")]
mod gui;

fn main() {
    #[cfg(feature = "gui")]
    {
        gui::run();
    }

    #[cfg(not(feature = "gui"))]
    {
        // 无头模式预留（VC-9 打包/CI 用）
        println!("hermitix-vision headless core: not implemented yet");
    }
}
