//! Zapret app engine. One `Engine` per app; the Tauri layer maps commands onto it.
pub mod diag;
pub mod learn;
pub mod lists;
pub mod model;
pub mod net;
pub mod runner;
pub mod settings;
pub mod strategy;
pub mod sys;
pub mod util;

use model::*;
use settings::AppConfig;
use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use strategy::{ArgContext, StrategyDef};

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
    pub root: PathBuf,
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
        #[derive(serde::Deserialize)]
        struct F {
            presets: Vec<Preset>,
        }
        let presets_src = serde_json::from_str::<F>(presets_json).map(|f| f.presets).unwrap_or_default();
        let cfg = settings::load_config(&root);
        let e = Arc::new(Self {
            root,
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
        let _ = lists::ensure_user_lists(&e.root);
        // First run: adopt the strategy the user installed with service.bat.
        {
            let mut c = e.cfg.lock().unwrap();
            if c.strategy.is_none() {
                c.strategy = sys::installed_strategy();
                let _ = settings::save_config(&e.root, &c);
            }
        }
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

    fn save_cfg(&self, c: &AppConfig) {
        if let Err(e) = settings::save_config(&self.root, c) {
            self.log(LogLevel::Error, LogSource::App, format!("Can't save app settings: {e}"));
        }
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.root.join("bin")
    }

    pub fn zapret_version(&self) -> String {
        util::read_text(&self.root.join("service.bat"))
            .and_then(|t| {
                t.lines().find_map(|l| {
                    l.trim().strip_prefix("set \"LOCAL_VERSION=").and_then(|r| r.strip_suffix('"')).map(str::to_string)
                })
            })
            .unwrap_or_else(|| "unknown".into())
    }

    fn set_transition(&self, t: Option<BypassState>) {
        *self.transition.lock().unwrap() = t;
        self.emit_status();
    }

    pub fn emit_status(&self) {
        let s = self.status();
        self.emit("status", &s);
    }

    // ---------------- strategies & args ----------------

    pub fn strategy_defs(&self) -> Vec<StrategyDef> {
        strategy::discover(&self.root)
    }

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

    fn unexclude_set(&self) -> Vec<String> {
        let c = self.cfg.lock().unwrap();
        let mut s = BTreeSet::new();
        for p in &self.presets_src {
            if c.enabled_presets.contains(&p.id) {
                s.extend(p.unexclude.iter().cloned());
            }
        }
        s.into_iter().collect()
    }

    /// winws2 args for a strategy with current settings. `write` also materializes list-exclude-app.txt.
    pub fn effective_args(&self, strategy_id: &str, write: bool) -> R<String> {
        let def = self
            .strategy_defs()
            .into_iter()
            .find(|d| d.id == strategy_id)
            .ok_or_else(|| format!("Strategy \"{strategy_id}\" not found"))?;
        let template = def.template.ok_or_else(|| format!("Can't read \"{strategy_id}\": {}", def.parse_error.unwrap_or_default()))?;
        let (mode, tcp, udp) = settings::read_game_filter(&self.root);
        let yt = settings::read_youtube_ws(&self.root);
        let udp_any = self.cfg.lock().unwrap().udp_any_ip;
        let unex = self.unexclude_set();
        let override_name = if write {
            lists::write_effective_exclude(&self.root, &unex).map_err(|e| e.to_string())?
        } else if unex.is_empty() {
            None
        } else {
            Some(lists::EXCLUDE_APP_FILE.to_string())
        };
        let ctx = ArgContext::new(mode, &tcp, &udp, udp_any, yt, override_name);
        Ok(strategy::build_args(&template, &ctx))
    }

    pub fn service_bin_path(&self, args: &str) -> String {
        format!("\"{}\" {}", self.bin_dir().join("winws2.exe").display(), args)
    }

    fn selected_strategy(&self) -> R<String> {
        self.cfg
            .lock()
            .unwrap()
            .strategy
            .clone()
            .or_else(sys::installed_strategy)
            .ok_or_else(|| "Choose a strategy first".to_string())
    }

    // ---------------- status ----------------

    pub fn status(&self) -> Status {
        let service = sys::service_state(sys::SERVICE_NAME);
        let windivert = sys::service_state("WinDivert");
        let winws = sys::winws_running();
        let installed = if service == ServiceState::NotInstalled { None } else { sys::installed_strategy() };
        let manual_alive = {
            let mut m = self.manual.lock().unwrap();
            match m.as_mut() {
                Some(r) => matches!(r.child.try_wait(), Ok(None)),
                None => false,
            }
        };
        let mode = if service == ServiceState::Running {
            Some(RunMode::Service)
        } else if manual_alive {
            Some(RunMode::Manual)
        } else if winws {
            Some(RunMode::External)
        } else {
            None
        };
        let mut error = None;
        let bypass = if let Some(t) = *self.transition.lock().unwrap() {
            t
        } else if service == ServiceState::StartPending {
            BypassState::Starting
        } else if service == ServiceState::StopPending {
            BypassState::Stopping
        } else if mode.is_some() {
            BypassState::On
        } else if service == ServiceState::Stopped {
            error = Some("The zapret service is installed but not running. Turn it on again or try another strategy.".into());
            BypassState::Error
        } else {
            BypassState::Off
        };

        let pending_restart = (|| {
            let strategy = self.cfg.lock().unwrap().strategy.clone()?;
            let expected = self.effective_args(&strategy, false).ok()?;
            if service != ServiceState::NotInstalled {
                if self.cfg.lock().unwrap().restart_needed {
                    return Some(true);
                }
                let img = sys::service_image_path(sys::SERVICE_NAME)?;
                let want = self.service_bin_path(&expected);
                Some(strategy::tokenize(&img) != strategy::tokenize(&want))
            } else if manual_alive {
                let m = self.manual.lock().unwrap();
                Some(m.as_ref().is_some_and(|r| r.args != expected && r.strategy == strategy))
            } else {
                Some(false)
            }
        })()
        .unwrap_or(false);

        Status {
            bypass,
            mode,
            service,
            windivert,
            winws_running: winws,
            installed_strategy: installed,
            pending_restart,
            error,
            is_admin: sys::is_admin(),
            zapret_version: self.zapret_version(),
            app_version: self.app_version.clone(),
            root_dir: self.root.display().to_string(),
        }
    }

    // ---------------- control ----------------

    /// Everything that must be in place before winws2 starts.
    fn prepare_launch(&self) {
        let _ = lists::ensure_user_lists(&self.root);
        self.refresh_dynamic_ips();
        if let Err(e) = self.sync_lists() {
            self.log(LogLevel::Warn, LogSource::App, format!("Couldn't update app-managed lists: {e}"));
        }
        sys::enable_tcp_timestamps();
    }

    pub fn turn_on(&self) -> R<Status> {
        let _g = self.op_lock.lock().unwrap();
        let strategy = self.selected_strategy()?;
        self.set_transition(Some(BypassState::Starting));
        let res = self.install_service(&strategy);
        self.set_transition(None);
        match res {
            Ok(()) => {
                self.log(LogLevel::Info, LogSource::Service, format!("Bypass is on with strategy \"{strategy}\""));
                Ok(self.status())
            }
            Err(e) => {
                self.log(LogLevel::Error, LogSource::Service, format!("Couldn't turn on: {e}"));
                Err(e)
            }
        }
    }

    fn install_service(&self, strategy: &str) -> R<()> {
        self.stop_manual_inner(false);
        self.prepare_launch();
        let args = self.effective_args(strategy, true)?;
        let bin_path = self.service_bin_path(&args);
        self.log(LogLevel::Info, LogSource::Service, format!("Installing service: {bin_path}"));
        let _ = sys::stop_service(sys::SERVICE_NAME, 8000);
        sys::delete_service(sys::SERVICE_NAME)?;
        // A general*.bat window may still be running winws2 — it would double-process traffic.
        if sys::winws_running() {
            self.log(LogLevel::Warn, LogSource::App, "Stopping winws2 started outside the app");
            sys::kill_winws();
            std::thread::sleep(Duration::from_millis(500));
        }
        // Deleting can be delayed while handles are open; retry create for a bit.
        let mut last = String::new();
        for _ in 0..20 {
            match sys::create_service(sys::SERVICE_NAME, &bin_path, "Zapret DPI bypass software") {
                Ok(()) => {
                    last.clear();
                    break;
                }
                Err(e) => {
                    last = e;
                    std::thread::sleep(Duration::from_millis(300));
                }
            }
        }
        if !last.is_empty() {
            return Err(last);
        }
        sys::set_installed_strategy(strategy)?;
        sys::start_service(sys::SERVICE_NAME)?;
        for _ in 0..25 {
            if sys::service_state(sys::SERVICE_NAME) == ServiceState::Running {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        std::thread::sleep(Duration::from_millis(700));
        if sys::service_state(sys::SERVICE_NAME) != ServiceState::Running {
            return Err("The service started and then stopped. This strategy may not work on this PC; check Logs or Diagnostics.".into());
        }
        let mut c = self.cfg.lock().unwrap();
        c.restart_needed = false;
        self.save_cfg(&c);
        Ok(())
    }

    /// Port of service.bat :service_remove.
    pub fn turn_off(&self) -> R<Status> {
        let _g = self.op_lock.lock().unwrap();
        self.set_transition(Some(BypassState::Stopping));
        self.stop_manual_inner(false);
        let r = (|| {
            sys::stop_service(sys::SERVICE_NAME, 10000).ok();
            sys::delete_service(sys::SERVICE_NAME)?;
            sys::kill_winws();
            for wd in ["WinDivert", "WinDivert14"] {
                let _ = sys::stop_service(wd, 5000);
                let _ = sys::delete_service(wd);
            }
            Ok::<_, String>(())
        })();
        self.set_transition(None);
        match r {
            Ok(()) => {
                self.log(LogLevel::Info, LogSource::Service, "Bypass is off (service removed)");
                Ok(self.status())
            }
            Err(e) => {
                self.log(LogLevel::Error, LogSource::Service, format!("Couldn't turn off: {e}"));
                Err(e)
            }
        }
    }

    pub fn apply_changes(self: &Arc<Self>) -> R<Status> {
        let manual = self.manual.lock().unwrap().as_ref().map(|m| m.strategy.clone());
        if sys::service_state(sys::SERVICE_NAME) != ServiceState::NotInstalled {
            self.turn_on()
        } else if let Some(s) = manual {
            self.try_strategy(&s)
        } else {
            Ok(self.status())
        }
    }

    /// Run a strategy temporarily without the service (stops the service while trying).
    pub fn try_strategy(self: &Arc<Self>, id: &str) -> R<Status> {
        let _g = self.op_lock.lock().unwrap();
        self.set_transition(Some(BypassState::Starting));
        let r = self.start_manual(id);
        self.set_transition(None);
        r.map(|_| self.status())
    }

    pub fn start_manual(self: &Arc<Self>, id: &str) -> R<()> {
        let prev_resume = self.stop_manual_inner(false);
        let mut resume_service = prev_resume;
        if sys::service_state(sys::SERVICE_NAME) == ServiceState::Running {
            sys::stop_service(sys::SERVICE_NAME, 10000)?;
            resume_service = true;
        }
        if sys::winws_running() {
            sys::kill_winws();
            std::thread::sleep(Duration::from_millis(400));
        }
        self.prepare_launch();
        let args = self.effective_args(id, true)?;
        let mut child = sys::spawn_winws(&self.bin_dir(), &args).map_err(|e| format!("Can't start winws2.exe: {e}"))?;
        self.log(LogLevel::Info, LogSource::Winws, format!("Started \"{id}\" (pid {})", child.id()));
        self.pipe_output(&mut child);
        *self.manual.lock().unwrap() = Some(ManualRun { child, strategy: id.to_string(), args, resume_service });
        // winws2 exits quickly on bad args; give it a moment
        std::thread::sleep(Duration::from_millis(900));
        let mut m = self.manual.lock().unwrap();
        if let Some(r) = m.as_mut() {
            if let Ok(Some(code)) = r.child.try_wait() {
                let resume = r.resume_service;
                *m = None;
                drop(m);
                if resume {
                    let _ = sys::start_service(sys::SERVICE_NAME);
                }
                return Err(format!("winws2 exited right away (code {code}). See Logs for details."));
            }
        }
        Ok(())
    }

    fn pipe_output(self: &Arc<Self>, child: &mut Child) {
        use std::io::{BufRead, BufReader};
        if let Some(out) = child.stdout.take() {
            let me = Arc::clone(self);
            std::thread::spawn(move || {
                for l in BufReader::new(out).lines().map_while(Result::ok) {
                    me.log(LogLevel::Info, LogSource::Winws, l);
                }
            });
        }
        if let Some(err) = child.stderr.take() {
            let me = Arc::clone(self);
            std::thread::spawn(move || {
                for l in BufReader::new(err).lines().map_while(Result::ok) {
                    me.log(LogLevel::Warn, LogSource::Winws, l);
                }
            });
        }
    }

    /// Kill the manual run. Returns whether the service should be resumed; resumes it if `resume`.
    fn stop_manual_inner(&self, resume: bool) -> bool {
        let taken = self.manual.lock().unwrap().take();
        let Some(mut r) = taken else { return false };
        let _ = r.child.kill();
        let _ = r.child.wait();
        self.log(LogLevel::Info, LogSource::Winws, format!("Stopped \"{}\"", r.strategy));
        if resume && r.resume_service {
            if let Err(e) = sys::start_service(sys::SERVICE_NAME) {
                self.log(LogLevel::Warn, LogSource::Service, e);
            }
        }
        r.resume_service
    }

    pub fn stop_try(&self) -> R<Status> {
        let _g = self.op_lock.lock().unwrap();
        self.stop_manual_inner(true);
        Ok(self.status())
    }

    /// On app exit: stop a manual run (the service keeps running by design).
    pub fn shutdown(&self) {
        self.test_cancel.store(true, Ordering::SeqCst);
        self.learn_cancel.store(true, Ordering::SeqCst);
        self.stop_manual_inner(true);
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
                sys_autostart(v)?;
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
        self.sync_ipset_block().map_err(io)
    }

    pub fn get_fakes(&self) -> FakesInfo {
        use sha2::{Digest, Sha256};
        let bin = self.bin_dir();
        let hash = |p: &Path| std::fs::read(p).ok().map(|b| Sha256::digest(&b).to_vec());
        let mut options: Vec<(String, Option<Vec<u8>>)> = std::fs::read_dir(&bin)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("bin")))
                    .filter_map(|p| {
                        let stem = p.file_stem()?.to_string_lossy().to_string();
                        (!stem.starts_with("ACTIVE_")).then(|| (stem, hash(&p)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        options.sort_by(|a, b| a.0.cmp(&b.0));
        let find = |active: &str| {
            let h = hash(&bin.join(active))?;
            options.iter().find(|(_, oh)| oh.as_ref() == Some(&h)).map(|(n, _)| n.clone())
        };
        FakesInfo {
            discord_udp: find("ACTIVE_DISCORD_UDP.bin"),
            game_udp: find("ACTIVE_GAME_UDP.bin"),
            options: options.into_iter().map(|(n, _)| n).collect(),
        }
    }

    pub fn set_fake(&self, kind: &str, name: &str) -> R<FakesInfo> {
        let target = match kind {
            "discordUdp" => "ACTIVE_DISCORD_UDP.bin",
            "gameUdp" => "ACTIVE_GAME_UDP.bin",
            _ => return Err(format!("Unknown fake type {kind}")),
        };
        if name.contains(['/', '\\']) || name.starts_with("ACTIVE_") {
            return Err("Invalid fake name".into());
        }
        let src = self.bin_dir().join(format!("{name}.bin"));
        if !src.exists() {
            return Err(format!("{name}.bin not found in bin"));
        }
        std::fs::copy(&src, self.bin_dir().join(target)).map_err(|e| e.to_string())?;
        if sys::service_state(sys::SERVICE_NAME) != ServiceState::NotInstalled || self.manual.lock().unwrap().is_some() {
            let mut c = self.cfg.lock().unwrap();
            c.restart_needed = true;
            self.save_cfg(&c);
        }
        self.log(LogLevel::Info, LogSource::App, format!("{target} replaced with {name}.bin"));
        self.emit_status();
        Ok(self.get_fakes())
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

    fn refresh_dynamic_ips(&self) {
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
        Ok(self.get_custom_entries())
    }

    // ---------------- updates ----------------

    pub fn check_updates(&self) -> UpdateInfo {
        let current = self.zapret_version();
        let release_url = "https://github.com/MaximKabaev/zapret-discord-youtube/releases/latest".to_string();
        match net::get_text(net::VERSION_URL) {
            Ok(v) => {
                let latest = v.trim().to_string();
                UpdateInfo { has_update: latest != current, latest: Some(latest), current, release_url, error: None }
            }
            Err(e) => UpdateInfo { current, latest: None, has_update: false, release_url, error: Some(e) },
        }
    }

    pub fn update_ipset_list(&self) -> R<()> {
        let text = net::get_text(net::IPSET_URL)?;
        if text.lines().filter(|l| !l.trim().is_empty()).count() < 100 {
            return Err("Downloaded list looks wrong (too short); kept the current one".into());
        }
        util::write_text(&settings::ipset_file(&self.root), &text).map_err(|e| e.to_string())?;
        self.sync_ipset_block().map_err(|e| e.to_string())?;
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

    pub fn apply_hosts(&self) -> R<HostsInfo> {
        let repo = net::get_text(net::HOSTS_URL)?;
        let path = hosts_path();
        let local = util::read_text(&path).unwrap_or_default();
        let backup = path.with_file_name(format!("hosts.zapret-backup-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        std::fs::write(&backup, local.as_bytes()).map_err(|e| format!("Can't back up hosts: {e}"))?;
        let repo_lines: Vec<&str> = util::data_lines(&repo).collect();
        let names: BTreeSet<String> =
            repo_lines.iter().filter_map(|l| l.split_whitespace().nth(1)).map(|s| s.to_ascii_lowercase()).collect();
        // drop our old block and any old line for the same host names
        let (outside, _) = lists::split_block(&local);
        let kept: Vec<&str> = outside
            .iter()
            .map(String::as_str)
            .filter(|l| {
                let t = l.trim();
                if t.starts_with('#') || t.is_empty() {
                    return true;
                }
                !t.split_whitespace().nth(1).is_some_and(|h| names.contains(&h.to_ascii_lowercase()))
            })
            .collect();
        let mut out = kept.join("\r\n");
        while out.ends_with("\r\n\r\n") {
            out.truncate(out.len() - 2);
        }
        out.push_str("\r\n");
        out.push_str(lists::BLOCK_START);
        out.push_str("\r\n");
        for l in &repo_lines {
            out.push_str(l);
            out.push_str("\r\n");
        }
        out.push_str(lists::BLOCK_END);
        out.push_str("\r\n");
        std::fs::write(&path, out.as_bytes()).map_err(|e| format!("Can't write hosts (antivirus may block it): {e}"))?;
        let _ = sys::run_hidden("ipconfig", &["/flushdns"]);
        self.log(LogLevel::Info, LogSource::App, format!("hosts updated, backup saved as {}", backup.display()));
        Ok(self.check_hosts())
    }
}

pub fn hosts_path() -> PathBuf {
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    PathBuf::from(sys_root).join(r"System32\drivers\etc\hosts")
}

/// Start the app elevated at login via Task Scheduler (no UAC prompt each boot).
fn sys_autostart(on: bool) -> R<()> {
    if !cfg!(windows) {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = if on {
        let tr = format!("\"{}\" --minimized", exe.display());
        sys::run_hidden("schtasks", &["/Create", "/TN", "Zapret App", "/TR", &tr, "/SC", "ONLOGON", "/RL", "HIGHEST", "/F"])
    } else {
        sys::run_hidden("schtasks", &["/Delete", "/TN", "Zapret App", "/F"])
    }
    .map_err(|e| e.to_string())?;
    if out.status.success() || !on {
        Ok(())
    } else {
        Err(format!("Task Scheduler: {}", sys::output_text(&out).trim()))
    }
}
