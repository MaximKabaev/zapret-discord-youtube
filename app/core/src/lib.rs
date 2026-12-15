//! Zapret app engine. One `Engine` per app; the Tauri layer maps commands onto it.
#[cfg(not(target_os = "macos"))]
pub mod diag;
pub mod learn;
pub mod lists;
pub mod mac_strategy;
pub mod model;
pub mod net;
pub mod runner;
pub mod settings;
pub mod strategy;
pub mod sys;
pub mod util;
#[cfg(unix)]
pub mod zctl;

#[cfg(not(target_os = "macos"))]
mod engine_win;
#[cfg(not(target_os = "macos"))]
pub use engine_win::{hosts_path, PLATFORM};
#[cfg(not(target_os = "macos"))]
use engine_win::platform_autostart;
#[cfg(target_os = "macos")]
mod engine_mac;
#[cfg(target_os = "macos")]
pub use engine_mac::{default_root, diag, hosts_path, PLATFORM};
#[cfg(target_os = "macos")]
use engine_mac::platform_autostart;

use model::*;
use settings::AppConfig;
use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

pub type Emit = Box<dyn Fn(&str, serde_json::Value) + Send + Sync>;
pub type R<T> = Result<T, String>;

pub struct ManualRun {
    pub child: Child,
    pub strategy: String,
    pub args: String,
    /// Restart the service when the try ends.
    pub resume_service: bool,
}

pub struct Engine {
    /// Windows: the zapret folder (service.bat, bin, lists, utils). macOS: the app's own state folder
    /// (~/Library/Application Support/Zapret) with the same lists/ and utils/ layout.
    pub root: PathBuf,
    /// Where the engine's shipped files live. Windows: same as `root`. macOS: the app bundle's
    /// `zapret-mac` resources (zapretd, strategies, lists, fakes).
    pub res_dir: PathBuf,
    pub cfg: Mutex<AppConfig>,
    presets_src: Vec<Preset>,
    logs: Mutex<VecDeque<LogLine>>,
    pub manual: Mutex<Option<ManualRun>>,
    transition: Mutex<Option<BypassState>>,
    pub test: Mutex<TestProgress>,
    pub test_cancel: AtomicBool,
    pub learn: Mutex<LearnProgress>,
    pub learn_cancel: AtomicBool,
    op_lock: Mutex<()>,
    emit: Emit,
    pub app_version: String,
}

/// Find the zapret folder: ZAPRET_ROOT, else walk up from `start` until service.bat or bin/winws2.exe.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    if let Ok(r) = std::env::var("ZAPRET_ROOT") {
        let p = PathBuf::from(r);
        if p.join("bin").exists() {
            return Some(p);
        }
    }
    let mut cur = Some(start);
    while let Some(d) = cur {
        if d.join("service.bat").exists() || d.join("bin").join("winws2.exe").exists() {
            return Some(d.to_path_buf());
        }
        cur = d.parent();
    }
    None
}

impl Engine {
    pub fn new(root: PathBuf, presets_json: &str, app_version: &str, emit: Emit) -> Arc<Self> {
        let res = root.clone();
        Self::new_with_resources(root, res, presets_json, app_version, emit)
    }

    pub fn new_with_resources(root: PathBuf, res_dir: PathBuf, presets_json: &str, app_version: &str, emit: Emit) -> Arc<Self> {
        #[derive(serde::Deserialize)]
        struct F {
            presets: Vec<Preset>,
        }
        let presets_src = serde_json::from_str::<F>(presets_json).map(|f| f.presets).unwrap_or_default();
        let _ = std::fs::create_dir_all(root.join("utils"));
        let cfg = settings::load_config(&root);
        let e = Arc::new(Self {
            root,
            res_dir,
            cfg: Mutex::new(cfg),
            presets_src,
            logs: Mutex::new(VecDeque::new()),
            manual: Mutex::new(None),
            transition: Mutex::new(None),
            test: Mutex::new(TestProgress::default()),
            test_cancel: AtomicBool::new(false),
            learn: Mutex::new(LearnProgress::default()),
            learn_cancel: AtomicBool::new(false),
            op_lock: Mutex::new(()),
            emit,
            app_version: app_version.to_string(),
        });
        e.platform_init();
        let _ = lists::ensure_user_lists(&e.root);
        e.log(LogLevel::Info, LogSource::App, format!("Zapret app {} started in {}", e.app_version, e.root.display()));
        e
    }

    // ---------------- infra ----------------

    pub fn emit(&self, event: &str, payload: impl serde::Serialize) {
        if let Ok(v) = serde_json::to_value(payload) {
            (self.emit)(event, v);
        }
    }

    pub fn log(&self, level: LogLevel, source: LogSource, text: impl Into<String>) {
        let line = LogLine { ts: util::now_iso(), level, source, text: text.into() };
        {
            let mut l = self.logs.lock().unwrap();
            l.push_back(line.clone());
            while l.len() > 3000 {
                l.pop_front();
            }
        }
        self.emit("log", &line);
    }

    pub fn get_logs(&self) -> Vec<LogLine> {
        self.logs.lock().unwrap().iter().cloned().collect()
    }

    pub(crate) fn save_cfg(&self, c: &AppConfig) {
        if let Err(e) = settings::save_config(&self.root, c) {
            self.log(LogLevel::Error, LogSource::App, format!("Can't save app settings: {e}"));
        }
    }

    pub(crate) fn set_transition(&self, t: Option<BypassState>) {
        *self.transition.lock().unwrap() = t;
        self.emit_status();
    }

    pub fn emit_status(&self) {
        let s = self.status();
        self.emit("status", &s);
    }

    // ---------------- strategies & args ----------------


    pub fn list_strategies(&self) -> Vec<Strategy> {
        let c = self.cfg.lock().unwrap();
        let best = c.last_ranking.first().cloned();
        self.strategy_defs()
            .into_iter()
            .map(|d| {
                let last = c.tests.get(&d.id).cloned();
                let recommended = best.as_deref() == Some(d.id.as_str())
                    && last.as_ref().is_some_and(|t| matches!(t.verdict, Verdict::Works | Verdict::Partial));
                Strategy {
                    id: d.id,
                    label: d.label,
                    family: d.family,
                    menu_index: d.menu_index,
                    profiles: d.profiles,
                    parse_error: d.parse_error,
                    last_test: last,
                    recommended,
                }
            })
            .collect()
    }

    pub(crate) fn unexclude_set(&self) -> Vec<String> {
        let c = self.cfg.lock().unwrap();
        let mut s = BTreeSet::new();
        for p in &self.presets_src {
            if c.enabled_presets.contains(&p.id) {
                s.extend(p.unexclude.iter().cloned());
            }
        }
        s.into_iter().collect()
    }


    // ---------------- settings ----------------

    pub fn get_settings(&self) -> Settings {
        let (mode, tcp, udp) = settings::read_game_filter(&self.root);
        let c = self.cfg.lock().unwrap();
        Settings {
            strategy: c.strategy.clone(),
            game_filter: GameFilter { mode, tcp_ports: tcp, udp_ports: udp, udp_any_ip: c.udp_any_ip },
            ipset: settings::read_ipset_mode(&self.root),
            youtube_ws: settings::read_youtube_ws(&self.root),
            auto_update_check: settings::read_check_updates(&self.root),
            app: c.app.clone(),
        }
    }

    pub fn update_settings(&self, p: SettingsPatch) -> R<Settings> {
        let io = |e: std::io::Error| e.to_string();
        if let Some(s) = p.strategy {
            if let Some(id) = &s {
                if !self.strategy_defs().iter().any(|d| &d.id == id) {
                    return Err(format!("Strategy \"{id}\" not found"));
                }
            }
            let mut c = self.cfg.lock().unwrap();
            c.strategy = s;
            self.save_cfg(&c);
        }
        if let Some(g) = p.game_filter {
            let (mut mode, mut tcp, mut udp) = settings::read_game_filter(&self.root);
            if let Some(m) = g.mode {
                mode = m;
            }
            if let Some(t) = g.tcp_ports {
                tcp = settings::validate_ports(&t).ok_or("Invalid TCP ports. Example: 1024-65535 or 1024-1934,1936-65535")?;
            }
            if let Some(u) = g.udp_ports {
                udp = settings::validate_ports(&u).ok_or("Invalid UDP ports. Example: 1024-65535 or 1024-1934,1936-65535")?;
            }
            settings::write_game_filter(&self.root, mode, &tcp, &udp).map_err(io)?;
            if let Some(a) = g.udp_any_ip {
                let mut c = self.cfg.lock().unwrap();
                c.udp_any_ip = a;
                self.save_cfg(&c);
            }
        }
        if let Some(m) = p.ipset {
            self.set_ipset_mode(m)?;
        }
        if let Some(y) = p.youtube_ws {
            settings::write_youtube_ws(&self.root, y).map_err(io)?;
        }
        if let Some(a) = p.auto_update_check {
            settings::write_check_updates(&self.root, a).map_err(io)?;
        }
        if let Some(a) = p.app {
            let mut c = self.cfg.lock().unwrap();
            if let Some(v) = a.language {
                c.app.language = v;
            }
            if let Some(v) = a.theme {
                c.app.theme = v;
            }
            if let Some(v) = a.close_to_tray {
                c.app.close_to_tray = v;
            }
            if let Some(v) = a.launch_at_login {
                platform_autostart(v)?;
                c.app.launch_at_login = v;
            }
            self.save_cfg(&c);
        }
        self.emit_status();
        Ok(self.get_settings())
    }

    /// Port of service.bat :ipset_switch, but to a target mode.
    pub fn set_ipset_mode(&self, target: IpsetMode) -> R<()> {
        let cur = settings::read_ipset_mode(&self.root);
        if cur == target {
            return Ok(());
        }
        let file = settings::ipset_file(&self.root);
        let backup = settings::ipset_backup(&self.root);
        let io = |e: std::io::Error| e.to_string();
        if cur == IpsetMode::Loaded {
            if backup.exists() {
                std::fs::remove_file(&backup).map_err(io)?;
            }
            std::fs::rename(&file, &backup).map_err(io)?;
        }
        match target {
            IpsetMode::None => util::write_text(&file, &format!("{}\r\n", settings::IPSET_PLACEHOLDER)).map_err(io)?,
            IpsetMode::Any => util::write_text(&file, "").map_err(io)?,
            IpsetMode::Loaded => {
                if backup.exists() {
                    if file.exists() {
                        std::fs::remove_file(&file).map_err(io)?;
                    }
                    std::fs::rename(&backup, &file).map_err(io)?;
                } else {
                    self.update_ipset_list()?;
                }
            }
        }
        self.log(LogLevel::Info, LogSource::App, format!("IP list mode: {} → {}", cur.as_str(), target.as_str()));
        self.sync_ipset_block().map_err(io)?;
        self.lists_changed();
        Ok(())
    }


    // ---------------- presets & lists ----------------

    pub fn list_presets(&self) -> Vec<Preset> {
        let c = self.cfg.lock().unwrap();
        self.presets_src
            .iter()
            .cloned()
            .map(|mut p| {
                p.enabled = p.builtin || c.enabled_presets.contains(&p.id);
                if let Some(ips) = c.dynamic_ips.get(&p.id) {
                    if p.ip_ranges.is_empty() {
                        p.ip_ranges = ips.clone();
                    }
                }
                p
            })
            .collect()
    }

    pub fn set_preset_enabled(&self, id: &str, enabled: bool) -> R<(Vec<Preset>, Settings)> {
        let preset = self.presets_src.iter().find(|p| p.id == id).cloned().ok_or("Unknown preset")?;
        if preset.builtin {
            return Ok((self.list_presets(), self.get_settings()));
        }
        {
            let mut c = self.cfg.lock().unwrap();
            c.enabled_presets.retain(|x| x != id);
            if enabled {
                c.enabled_presets.push(id.to_string());
            }
            self.save_cfg(&c);
        }
        if enabled {
            self.apply_requirements(&preset.requires)?;
            if preset.dynamic_ip_source.is_some() {
                self.refresh_dynamic_ips();
            }
        } else {
            self.release_requirements()?;
        }
        self.sync_lists().map_err(|e| e.to_string())?;
        self.lists_changed();
        self.log(LogLevel::Info, LogSource::App, format!("{} {}", preset.name, if enabled { "added" } else { "removed" }));
        self.emit_status();
        Ok((self.list_presets(), self.get_settings()))
    }

    fn apply_requirements(&self, req: &PresetRequires) -> R<()> {
        let (mode, tcp, udp) = settings::read_game_filter(&self.root);
        if let Some(need) = req.game_filter {
            let t = mode.has_tcp() || need.has_tcp();
            let u = mode.has_udp() || need.has_udp();
            let new = match (t, u) {
                (true, true) => GameFilterMode::All,
                (true, false) => GameFilterMode::Tcp,
                (false, true) => GameFilterMode::Udp,
                _ => GameFilterMode::Disabled,
            };
            if new != mode {
                let mut c = self.cfg.lock().unwrap();
                c.auto.prev_game_filter.get_or_insert(mode);
                self.save_cfg(&c);
                drop(c);
                settings::write_game_filter(&self.root, new, &tcp, &udp).map_err(|e| e.to_string())?;
            }
        }
        if req.ipset == Some(IpsetMode::Loaded) {
            let cur = settings::read_ipset_mode(&self.root);
            if cur == IpsetMode::None {
                {
                    let mut c = self.cfg.lock().unwrap();
                    c.auto.prev_ipset.get_or_insert(cur);
                    self.save_cfg(&c);
                }
                self.set_ipset_mode(IpsetMode::Loaded)?;
            }
        }
        if req.udp_any_ip == Some(true) {
            let mut c = self.cfg.lock().unwrap();
            if !c.udp_any_ip {
                c.auto.prev_udp_any_ip.get_or_insert(false);
                c.udp_any_ip = true;
                self.save_cfg(&c);
            }
        }
        Ok(())
    }

    /// Restore settings a preset switched on, once no enabled preset needs them any more.
    fn release_requirements(&self) -> R<()> {
        let enabled: Vec<Preset> = {
            let c = self.cfg.lock().unwrap();
            self.presets_src.iter().filter(|p| c.enabled_presets.contains(&p.id)).cloned().collect()
        };
        let needs_gf = enabled.iter().any(|p| p.requires.game_filter.is_some());
        let needs_ip = enabled.iter().any(|p| p.requires.ipset.is_some());
        let needs_any = enabled.iter().any(|p| p.requires.udp_any_ip == Some(true));
        let auto = self.cfg.lock().unwrap().auto.clone();
        if !needs_gf {
            if let Some(m) = auto.prev_game_filter {
                let (_, tcp, udp) = settings::read_game_filter(&self.root);
                settings::write_game_filter(&self.root, m, &tcp, &udp).map_err(|e| e.to_string())?;
                self.cfg.lock().unwrap().auto.prev_game_filter = None;
            }
        }
        if !needs_ip {
            if let Some(m) = auto.prev_ipset {
                self.set_ipset_mode(m)?;
                self.cfg.lock().unwrap().auto.prev_ipset = None;
            }
        }
        if !needs_any {
            if let Some(v) = auto.prev_udp_any_ip {
                let mut c = self.cfg.lock().unwrap();
                c.udp_any_ip = v;
                c.auto.prev_udp_any_ip = None;
            }
        }
        let c = self.cfg.lock().unwrap();
        self.save_cfg(&c);
        Ok(())
    }

    pub(crate) fn refresh_dynamic_ips(&self) {
        let todo: Vec<(String, String)> = {
            let c = self.cfg.lock().unwrap();
            self.presets_src
                .iter()
                .filter(|p| c.enabled_presets.contains(&p.id))
                .filter_map(|p| p.dynamic_ip_source.clone().map(|s| (p.id.clone(), s)))
                .collect()
        };
        for (id, src) in todo {
            match net::fetch_dynamic_ips(&src) {
                Ok(ips) if !ips.is_empty() => {
                    self.log(LogLevel::Info, LogSource::App, format!("Fetched {} server addresses for {id}", ips.len()));
                    let mut c = self.cfg.lock().unwrap();
                    c.dynamic_ips.insert(id, ips);
                    self.save_cfg(&c);
                }
                Ok(_) => {}
                Err(e) => self.log(LogLevel::Warn, LogSource::App, format!("Couldn't refresh servers for {id} (using cached list): {e}")),
            }
        }
    }

    /// Write managed blocks + effective exclude list from enabled presets and custom IPs.
    pub fn sync_lists(&self) -> std::io::Result<()> {
        let domains: Vec<String> = {
            let c = self.cfg.lock().unwrap();
            let mut s = BTreeSet::new();
            for p in &self.presets_src {
                if c.enabled_presets.contains(&p.id) {
                    s.extend(p.domains.iter().cloned());
                }
            }
            s.into_iter().collect()
        };
        lists::set_block(&lists::general_user(&self.root), &domains)?;
        self.sync_ipset_block()?;
        lists::write_effective_exclude(&self.root, &self.unexclude_set())?;
        Ok(())
    }

    fn ipset_block_lines(&self) -> Vec<String> {
        let c = self.cfg.lock().unwrap();
        let mut s = BTreeSet::new();
        for p in &self.presets_src {
            if c.enabled_presets.contains(&p.id) {
                s.extend(p.ip_ranges.iter().cloned());
                if let Some(d) = c.dynamic_ips.get(&p.id) {
                    s.extend(d.iter().cloned());
                }
            }
        }
        s.extend(c.custom_ips.iter().cloned());
        s.into_iter().collect()
    }

    pub fn sync_ipset_block(&self) -> std::io::Result<()> {
        // "any" = empty file; adding lines would silently turn it into a filter.
        if settings::read_ipset_mode(&self.root) == IpsetMode::Any {
            return Ok(());
        }
        lists::set_block(&settings::ipset_file(&self.root), &self.ipset_block_lines())
    }

    pub fn get_custom_entries(&self) -> CustomEntries {
        CustomEntries {
            domains: lists::user_entries(&lists::general_user(&self.root)),
            excluded_domains: lists::user_entries(&lists::exclude_user(&self.root)),
            ips: self.cfg.lock().unwrap().custom_ips.clone(),
            excluded_ips: lists::user_entries(&lists::ipset_exclude_user(&self.root)),
        }
    }

    pub fn parse_entries(&self, text: &str) -> Vec<ParsedEntry> {
        let mut entries = lists::parse_entries(text);
        let mut domains = lists::builtin_domains(&self.root);
        domains.extend(lists::user_entries(&lists::general_user(&self.root)));
        let presets = self.list_presets();
        let mut ips: Vec<String> = self.cfg.lock().unwrap().custom_ips.clone();
        for p in presets.iter().filter(|p| p.enabled) {
            domains.extend(p.domains.iter().cloned());
            ips.extend(p.ip_ranges.iter().cloned());
        }
        for e in entries.iter_mut() {
            if let (Some(v), Some(k)) = (&e.value, e.kind) {
                e.already_covered = match k {
                    EntryKind::Domain => lists::domain_covered(v, domains.iter().map(String::as_str)),
                    EntryKind::Ip => lists::ip_covered(v, ips.iter().map(String::as_str)),
                };
            }
        }
        entries
    }

    pub fn add_entries(&self, values: &[String], list: &str) -> R<CustomEntries> {
        let io = |e: std::io::Error| e.to_string();
        let (mut doms, mut ips) = (Vec::new(), Vec::new());
        for v in values {
            let e = lists::parse_entry(v);
            match (e.value, e.kind) {
                (Some(v), Some(EntryKind::Domain)) => doms.push(v),
                (Some(v), Some(EntryKind::Ip)) => ips.push(v),
                _ => return Err(format!("\"{v}\" is not a domain, link or IP address")),
            }
        }
        match list {
            "bypass" => {
                if !doms.is_empty() {
                    lists::add_user_entries(&lists::general_user(&self.root), &doms).map_err(io)?;
                }
                if !ips.is_empty() {
                    {
                        let mut c = self.cfg.lock().unwrap();
                        for ip in ips {
                            if !c.custom_ips.contains(&ip) {
                                c.custom_ips.push(ip);
                            }
                        }
                        self.save_cfg(&c);
                    }
                    self.sync_ipset_block().map_err(io)?;
                }
            }
            "exclude" => {
                if !doms.is_empty() {
                    lists::add_user_entries(&lists::exclude_user(&self.root), &doms).map_err(io)?;
                }
                if !ips.is_empty() {
                    lists::add_user_entries(&lists::ipset_exclude_user(&self.root), &ips).map_err(io)?;
                }
            }
            _ => return Err("Unknown list".into()),
        }
        self.lists_changed();
        self.log(LogLevel::Info, LogSource::App, format!("Added to {list}: {}", values.join(", ")));
        Ok(self.get_custom_entries())
    }

    pub fn remove_entry(&self, value: &str, list: &str) -> R<CustomEntries> {
        let io = |e: std::io::Error| e.to_string();
        let is_ip = lists::parse_ip_or_cidr(value).is_some();
        match (list, is_ip) {
            ("bypass", false) => lists::remove_user_entry(&lists::general_user(&self.root), value).map_err(io)?,
            ("bypass", true) => {
                {
                    let mut c = self.cfg.lock().unwrap();
                    c.custom_ips.retain(|x| x != value);
                    self.save_cfg(&c);
                }
                self.sync_ipset_block().map_err(io)?;
            }
            ("exclude", false) => lists::remove_user_entry(&lists::exclude_user(&self.root), value).map_err(io)?,
            ("exclude", true) => lists::remove_user_entry(&lists::ipset_exclude_user(&self.root), value).map_err(io)?,
            _ => return Err("Unknown list".into()),
        }
        self.lists_changed();
        Ok(self.get_custom_entries())
    }

    // ---------------- updates ----------------

    /// Compare this app with the latest GitHub release (the release bundles the engine too).
    pub fn check_updates(&self) -> UpdateInfo {
        let current = self.app_version.clone();
        match net::latest_release() {
            Ok((tag, release_url)) => {
                let latest = tag.trim_start_matches("app-").trim_start_matches('v').to_string();
                let has_update = match (net::parse_version(&tag), net::parse_version(&current)) {
                    (Some(l), Some(c)) => l > c,
                    _ => false,
                };
                UpdateInfo { has_update, latest: Some(latest), current, release_url, error: None }
            }
            Err(e) => UpdateInfo { current, latest: None, has_update: false, release_url: net::RELEASES_URL.into(), error: Some(e) },
        }
    }

    pub fn update_ipset_list(&self) -> R<()> {
        let text = net::get_text(net::IPSET_URL)?;
        if text.lines().filter(|l| !l.trim().is_empty()).count() < 100 {
            return Err("Downloaded list looks wrong (too short); kept the current one".into());
        }
        util::write_text(&settings::ipset_file(&self.root), &text).map_err(|e| e.to_string())?;
        self.sync_ipset_block().map_err(|e| e.to_string())?;
        self.lists_changed();
        self.log(LogLevel::Info, LogSource::App, "IP list updated from the repository");
        Ok(())
    }

    pub fn check_hosts(&self) -> HostsInfo {
        match net::get_text(&format!("{}?t={}", net::HOSTS_URL, chrono::Local::now().timestamp())) {
            Err(e) => HostsInfo { up_to_date: false, missing_lines: vec![], error: Some(e) },
            Ok(repo) => {
                let local = util::read_text(&hosts_path()).unwrap_or_default();
                let norm = |l: &str| l.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
                let have: BTreeSet<String> = local.lines().map(norm).collect();
                let missing: Vec<String> =
                    util::data_lines(&repo).filter(|l| !have.contains(&norm(l))).map(str::to_string).collect();
                HostsInfo { up_to_date: missing.is_empty(), missing_lines: missing, error: None }
            }
        }
    }

}

#[cfg(test)]
mod preset_tests {
    use crate::model::Preset;

    #[test]
    fn presets_are_valid() {
        #[derive(serde::Deserialize)]
        struct F {
            presets: Vec<Preset>,
        }
        let f: F = serde_json::from_str(include_str!("../../presets.json")).expect("presets.json parses");
        let exclude = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lists/list-exclude.txt")).unwrap();
        let excluded: Vec<&str> = exclude.lines().map(str::trim).collect();
        let mut ids = std::collections::BTreeSet::new();
        for p in &f.presets {
            assert!(ids.insert(p.id.clone()), "duplicate id {}", p.id);
            assert!(["chat", "dev", "game", "media", "web"].contains(&p.category.as_str()), "{}: category", p.id);
            for d in &p.domains {
                assert!(crate::lists::is_valid_domain(d), "{}: bad domain {d}", p.id);
            }
            for ip in &p.ip_ranges {
                assert!(crate::lists::parse_ip_or_cidr(ip).is_some(), "{}: bad range {ip}", p.id);
            }
            for u in &p.unexclude {
                assert!(excluded.contains(&u.as_str()), "{}: {u} isn't in list-exclude.txt", p.id);
            }
            if p.description_ru.is_none() {
                eprintln!("note: {} has no Russian description", p.id);
            }
        }
        assert!(f.presets.len() >= 30);
    }
}
