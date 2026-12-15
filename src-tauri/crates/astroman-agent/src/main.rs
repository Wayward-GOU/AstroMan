//! AstroMan 通用压测包入口（无界面）。
//!
//! 仅依赖 proto / engine / cluster 三个独立 crate，不链接 Tauri / GTK / WebKit。

fn main() {
    std::process::exit(astroman_agent::main_entry());
}
