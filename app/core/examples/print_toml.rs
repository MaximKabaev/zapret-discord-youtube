//! Print the derived macOS strategy for a shipped one: cargo run --example print_toml -- "general (ALT11)" all
use zapret_core::mac_strategy::{build_toml, discover, TomlContext};
use zapret_core::model::GameFilterMode;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../mac-engine/strategies"));
    let id = a.get(1).map(String::as_str).unwrap_or("general (ALT11)");
    let mode = match a.get(2).map(String::as_str) {
        Some("all") => GameFilterMode::All,
        Some("tcp") => GameFilterMode::Tcp,
        Some("udp") => GameFilterMode::Udp,
        _ => GameFilterMode::Disabled,
    };
    let d = discover(dir).into_iter().find(|d| d.id == id).expect("no such strategy");
    let ctx = TomlContext { game_filter: mode, tcp_ports: "1024-65535".into(), udp_ports: "1024-65535".into(), udp_any_ip: true, exclude_override: Some("list-exclude-app.txt".into()) };
    print!("{}", build_toml(d.template.as_deref().unwrap(), &ctx));
}
