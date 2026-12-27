//! Settings stored in upstream's own files (so service.bat sees the same state), plus the
//! app's own config file `utils/zapret-app.json`.
use crate::model::*;
use crate::util::{read_text, write_text};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const IPSET_PLACEHOLDER: &str = "203.0.113.113/32";
pub const DEFAULT_PORTS: &str = "1024-65535";

fn utils(root: &Path) -> PathBuf {
    root.join("utils")
}

// ---------------- game filter (utils/game_filter.enabled) ----------------

/// Port of :validate_game_filter_range / :gf_validate_item. Returns normalized list or None.
pub fn validate_ports(input: &str) -> Option<String> {
    let s: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() {
        return None;
    }
    for item in s.split(',') {
        let (a, b) = match item.split_once('-') {
            Some((a, b)) => (a, b),
            None => (item, item),
        };
        let ok_num = |x: &str| !x.is_empty() && x.len() <= 5 && x.chars().all(|c| c.is_ascii_digit()) && !x.starts_with('0');
        if !ok_num(a) || !ok_num(b) {
            return None;
        }
        let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
        if a > 65535 || b > 65535 || a > b {
            return None;
        }
    }
    Some(s)
}

pub fn read_game_filter(root: &Path) -> (GameFilterMode, String, String) {
    let mut mode = GameFilterMode::Disabled;
    let mut tcp = DEFAULT_PORTS.to_string();
    let mut udp = DEFAULT_PORTS.to_string();
    let Some(text) = read_text(&utils(root).join("game_filter.enabled")) else {
        return (mode, tcp, udp);
    };
    let mut tcp_c = None;
    let mut udp_c = None;
    for line in text.lines() {
        let line = line.trim();
        let (k, v) = match line.split_once('=') {
            Some((k, v)) => (k.trim().to_ascii_lowercase(), v.trim().to_string()),
            None => (line.to_ascii_lowercase(), String::new()),
        };
        match k.as_str() {
            "mode" => {
                mode = match v.to_ascii_lowercase().as_str() {
                    "all" => GameFilterMode::All,
                    "tcp" => GameFilterMode::Tcp,
                    "udp" => GameFilterMode::Udp,
                    _ => GameFilterMode::Disabled,
                }
            }
            "all" => mode = GameFilterMode::All,
            "udp" if v.is_empty() => mode = GameFilterMode::Udp,
            "tcp" if v.is_empty() => mode = GameFilterMode::Tcp,
            "udp" => udp_c = Some(v),
            "tcp" => tcp_c = Some(v),
            _ => {}
        }
    }
    if let Some(v) = tcp_c.and_then(|v| validate_ports(&v)) {
        tcp = v;
    }
    if let Some(v) = udp_c.and_then(|v| validate_ports(&v)) {
        udp = v;
    }
    (mode, tcp, udp)
}

pub fn write_game_filter(root: &Path, mode: GameFilterMode, tcp: &str, udp: &str) -> std::io::Result<()> {
    write_text(
        &utils(root).join("game_filter.enabled"),
        &format!("mode={}\r\ntcp={}\r\nudp={}\r\n", mode.as_str(), tcp, udp),
    )
}

// ---------------- youtube ws (utils/youtube_ws.enabled) ----------------

pub fn read_youtube_ws(root: &Path) -> YoutubeWsMode {
    match read_text(&utils(root).join("youtube_ws.enabled")) {
        // Missing file: service.bat defaults to ws-disorder.
        None => YoutubeWsMode::WsDisorder,
        Some(t) => t
            .lines()
            .filter_map(|l| l.trim().strip_prefix("mode="))
            .filter_map(YoutubeWsMode::parse)
            .last()
            .unwrap_or(YoutubeWsMode::Disabled),
    }
}

pub fn write_youtube_ws(root: &Path, mode: YoutubeWsMode) -> std::io::Result<()> {
    write_text(&utils(root).join("youtube_ws.enabled"), &format!("mode={}\r\n", mode.as_str()))
}

// ---------------- auto-update flag ----------------

pub fn read_check_updates(root: &Path) -> bool {
    utils(root).join("check_updates.enabled").exists()
}

pub fn write_check_updates(root: &Path, on: bool) -> std::io::Result<()> {
    let p = utils(root).join("check_updates.enabled");
    if on {
        write_text(&p, "ENABLED\r\n")
    } else if p.exists() {
        std::fs::remove_file(p)
    } else {
        Ok(())
    }
}

// ---------------- ipset mode (contents of lists/ipset-all.txt) ----------------

pub fn ipset_file(root: &Path) -> PathBuf {
    root.join("lists").join("ipset-all.txt")
}
pub fn ipset_backup(root: &Path) -> PathBuf {
    root.join("lists").join("ipset-all.txt.backup")
}

/// Same rules as service.bat :ipset_switch_status.
pub fn read_ipset_mode(root: &Path) -> IpsetMode {
    match read_text(&ipset_file(root)) {
        None => IpsetMode::None, // file missing: treat as none (test script does the same)
        Some(t) if t.trim().is_empty() => IpsetMode::Any,
        Some(t) if t.contains(IPSET_PLACEHOLDER) => IpsetMode::None,
        Some(_) => IpsetMode::Loaded,
    }
}

// ---------------- app config (utils/zapret-app.json) ----------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoSettings {
    /// Values before a preset switched them on, so they can be restored when the last such preset is turned off.
    pub prev_game_filter: Option<GameFilterMode>,
    pub prev_ipset: Option<IpsetMode>,
    pub prev_udp_any_ip: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub strategy: Option<String>,
    pub enabled_presets: Vec<String>,
    pub custom_ips: Vec<String>,
    pub udp_any_ip: bool,
    pub app: AppPrefs,
    pub tests: BTreeMap<String, StrategyTestResult>,
    pub last_ranking: Vec<String>,
    /// Cached IPs for presets with a dynamic source (e.g. Valve SDR relays).
    pub dynamic_ips: BTreeMap<String, Vec<String>>,
    pub auto: AutoSettings,
    /// Set when something that needs a restart changed but isn't visible in the service command line (fakes).
    pub restart_needed: bool,
    /// Mac: whether the user wants the bypass on. The engine daemon always starts enabled at boot,
    /// so the app re-applies "off" when it launches.
    pub desired_on: Option<bool>,
    /// Mac: the one-time switch of the IP list to "none" (1.1.0 started it as "loaded") has run.
    pub mac_ipset_checked: bool,
}

pub fn config_path(root: &Path) -> PathBuf {
    utils(root).join("zapret-app.json")
}

pub fn load_config(root: &Path) -> AppConfig {
    read_text(&config_path(root))
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_config(root: &Path, cfg: &AppConfig) -> std::io::Result<()> {
    write_text(&config_path(root), &serde_json::to_string_pretty(cfg).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports() {
        assert_eq!(validate_ports("1024-65535").as_deref(), Some("1024-65535"));
        assert_eq!(validate_ports(" 1024-1934, 1936-65535 ").as_deref(), Some("1024-1934,1936-65535"));
        assert_eq!(validate_ports("80"), Some("80".into()));
        assert!(validate_ports("0-10").is_none());
        assert!(validate_ports("70000").is_none());
        assert!(validate_ports("500-100").is_none());
        assert!(validate_ports("abc").is_none());
        assert!(validate_ports("").is_none());
    }

    #[test]
    fn game_filter_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("utils")).unwrap();
        assert_eq!(read_game_filter(d.path()).0, GameFilterMode::Disabled);
        write_game_filter(d.path(), GameFilterMode::Udp, "1024-65535", "2000-3000").unwrap();
        let (m, t, u) = read_game_filter(d.path());
        assert_eq!((m, t.as_str(), u.as_str()), (GameFilterMode::Udp, "1024-65535", "2000-3000"));
        // legacy format
        std::fs::write(d.path().join("utils/game_filter.enabled"), "all\r\n").unwrap();
        assert_eq!(read_game_filter(d.path()).0, GameFilterMode::All);
    }

    #[test]
    fn youtube_ws_default() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(read_youtube_ws(d.path()), YoutubeWsMode::WsDisorder);
        std::fs::create_dir_all(d.path().join("utils")).unwrap();
        write_youtube_ws(d.path(), YoutubeWsMode::Disabled).unwrap();
        assert_eq!(read_youtube_ws(d.path()), YoutubeWsMode::Disabled);
    }
}
