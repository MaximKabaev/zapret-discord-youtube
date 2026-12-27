//! macOS engine: drives zapretd from naladwepo/zapret-for-mac (pf + BPF packet desync, launchd daemon).
//!
//! Layout:
//! - The app's own state lives in `~/Library/Application Support/Zapret` (`Engine::root`), with the
//!   same `lists/` and `utils/` layout as the Windows folder, so presets, lists and settings code is shared.
//! - The engine ships inside the app bundle (`Engine::res_dir` = Resources/zapret-mac).
//! - The first Turn on runs `setup.sh` as root (one password prompt): it copies the engine to
//!   `/Library/Application Support/zapret-mac`, makes the lists folder and `strategies/zapret-app.toml`
//!   writable by the admin group, and registers the launchd daemon.
//! - After that everything goes through the daemon's control socket, no password needed.
use crate::mac_strategy::{self, TomlContext, APP_STRATEGY};
use crate::model::*;
use crate::strategy::StrategyDef;
use crate::{lists, settings, util, zctl, Engine, R};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const PLATFORM: &str = "macos";
pub const DEFAULT_DATA: &str = "/Library/Application Support/zapret-mac";
const DEFAULT_STRATEGY: &str = "general (ALT11)";
/// Files the app owns in the engine's lists folder.
const MANAGED_LISTS: [&str; 5] =
    ["list-general-user.txt", "list-exclude-user.txt", "ipset-exclude-user.txt", "ipset-all.txt", lists::EXCLUDE_APP_FILE];

pub fn default_root() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home).join("Library/Application Support/Zapret")
}

pub fn hosts_path() -> PathBuf {
    PathBuf::from("/etc/hosts")
}

/// Members of "admin" can use the engine's control socket. Checked once per run (status polls every few seconds).
fn is_admin_user() -> bool {
    static ADMIN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ADMIN.get_or_init(|| {
        Command::new("/usr/bin/id")
            .arg("-Gn")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().any(|g| g == "admin"))
            .unwrap_or(false)
    })
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Run a shell command as root via the standard macOS password prompt.
fn run_admin(command: &str, prompt: &str) -> R<String> {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("do shell script \"{}\" with prompt \"{}\" with administrator privileges", esc(command), esc(prompt));
    let out = Command::new("/usr/bin/osascript").arg("-e").arg(script).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        if err.contains("-128") {
            Err("Cancelled: the password is needed to install the network engine.".into())
        } else {
            Err(format!("Setup failed: {}", err.trim()))
        }
    }
}

/// Write only when the content differs (keeps the daemon from reloading for nothing).
fn write_if_changed(path: &Path, text: &str) -> std::io::Result<bool> {
    if std::fs::read_to_string(path).ok().as_deref() == Some(text) {
        return Ok(false);
    }
    std::fs::write(path, text)?;
    Ok(true)
}

/// What to put back after strategy tests.
pub struct TestRestore {
    was_running: bool,
}

/// One strategy under test (nothing to clean up on macOS: the daemon just switches).
pub struct TestRun;

impl Engine {
    pub(crate) fn platform_init(self: &Arc<Self>) {
        let _ = std::fs::create_dir_all(self.root.join("lists"));
        // Seed the shipped lists the shared code reads (coverage checks, exclude override, ipset mode).
        if let Ok(rd) = std::fs::read_dir(self.res_dir.join("lists")) {
            for e in rd.flatten() {
                let dst = self.root.join("lists").join(e.file_name());
                if dst.exists() {
                    continue;
                }
                if e.file_name() == "ipset-all.txt" {
                    // Like the Windows release, the IP list starts as "none": the full list touches
                    // big unblocked hosts (Google, Apple, Akamai). Kept as the backup "loaded" restores.
                    let backup = settings::ipset_backup(&self.root);
                    if !backup.exists() {
                        let _ = std::fs::copy(e.path(), &backup);
                    }
                    let _ = util::write_text(&dst, &format!("{}\n", settings::IPSET_PLACEHOLDER));
                } else {
                    let _ = std::fs::copy(e.path(), dst);
                }
            }
        }
        self.fix_ipset_default();
        let _ = std::fs::copy(self.res_dir.join("utils/targets.txt"), self.root.join("utils/targets.txt"));
        {
            let mut c = self.cfg.lock().unwrap();
            if c.strategy.is_none() {
                c.strategy = Some(DEFAULT_STRATEGY.into());
                let _ = settings::save_config(&self.root, &c);
            }
        }
        // zapretd always comes up enabled at boot; honour "off" from the last session.
        if self.cfg.lock().unwrap().desired_on == Some(false) {
            let me = Arc::clone(self);
            std::thread::spawn(move || {
                if zctl::status().is_ok_and(|s| s.running) {
                    if zctl::stop().is_ok() {
                        me.log(LogLevel::Info, LogSource::Service, "Bypass kept off (it was off when you last used Zapret)");
                    }
                    me.emit_status();
                }
            });
        }
    }

    /// 1.1.0 started the IP list as "loaded". Once, switch it to "none" unless a preset needs it.
    fn fix_ipset_default(self: &Arc<Self>) {
        let loaded_by_old_default = {
            let mut c = self.cfg.lock().unwrap();
            if c.mac_ipset_checked {
                return;
            }
            c.mac_ipset_checked = true;
            let _ = settings::save_config(&self.root, &c);
            let needed = self.presets_src.iter().any(|p| c.enabled_presets.contains(&p.id) && p.requires.ipset.is_some());
            !needed && c.auto.prev_ipset.is_none() && settings::read_ipset_mode(&self.root) == IpsetMode::Loaded
        };
        if loaded_by_old_default {
            let me = Arc::clone(self);
            std::thread::spawn(move || match me.set_ipset_mode(IpsetMode::None) {
                Ok(()) => me.log(LogLevel::Info, LogSource::App, "IP list switched to \"none\": the full list slowed down unblocked sites"),
                Err(e) => me.log(LogLevel::Warn, LogSource::App, format!("Couldn't switch the IP list to \"none\": {e}")),
            });
        }
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.res_dir.clone()
    }

    pub fn zapret_version(&self) -> String {
        let v = util::read_text(&self.res_dir.join("VERSION")).unwrap_or_default();
        format!("zapret-for-mac {}", v.trim())
    }

    pub fn strategy_defs(&self) -> Vec<StrategyDef> {
        mac_strategy::discover(&self.res_dir.join("strategies"))
    }

    fn selected_strategy(&self) -> R<String> {
        Ok(self.cfg.lock().unwrap().strategy.clone().unwrap_or_else(|| DEFAULT_STRATEGY.into()))
    }

    /// The derived strategy for `strategy_id` with the current settings.
    pub fn app_toml(&self, strategy_id: &str) -> R<String> {
        let def = self
            .strategy_defs()
            .into_iter()
            .find(|d| d.id == strategy_id)
            .ok_or_else(|| format!("Strategy \"{strategy_id}\" not found"))?;
        let template = def.template.ok_or_else(|| format!("Can't read \"{strategy_id}\": {}", def.parse_error.unwrap_or_default()))?;
        let (mode, tcp, udp) = settings::read_game_filter(&self.root);
        let unex = self.unexclude_set();
        let ctx = TomlContext {
            game_filter: mode,
            tcp_ports: tcp,
            udp_ports: udp,
            udp_any_ip: self.cfg.lock().unwrap().udp_any_ip,
            exclude_override: (!unex.is_empty()).then(|| lists::EXCLUDE_APP_FILE.to_string()),
        };
        Ok(mac_strategy::build_toml(&template, &ctx))
    }

    fn engine_data_dir(&self, st: Option<&zctl::StatusData>) -> PathBuf {
        st.map(|s| s.data_dir.clone()).filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(DEFAULT_DATA))
    }

    fn staged_toml(&self) -> PathBuf {
        self.root.join("utils").join(format!("{APP_STRATEGY}.toml"))
    }

    /// Copy the app-managed lists (and optionally the strategy) into the engine. Err = no permission yet.
    fn push_files(&self, data: &Path, toml: Option<&str>) -> std::io::Result<bool> {
        let mut changed = false;
        for f in MANAGED_LISTS {
            let src = self.root.join("lists").join(f);
            if let Ok(text) = std::fs::read_to_string(&src) {
                changed |= write_if_changed(&data.join("lists").join(f), &text)?;
            }
        }
        if let Some(t) = toml {
            changed |= write_if_changed(&data.join("strategies").join(format!("{APP_STRATEGY}.toml")), t)?;
        }
        Ok(changed)
    }

    /// Install (or repair permissions of) the engine. One admin password prompt.
    fn run_setup(&self, data: &Path) -> R<()> {
        let script = self.res_dir.join("setup.sh");
        if !script.exists() {
            return Err("setup.sh is missing from the app bundle".into());
        }
        let cmd = format!(
            "/bin/sh {} {} {} {}",
            sh_quote(&script.display().to_string()),
            sh_quote(&self.res_dir.display().to_string()),
            sh_quote(&self.root.display().to_string()),
            sh_quote(&data.display().to_string()),
        );
        self.log(LogLevel::Info, LogSource::Service, "Installing the zapret engine (macOS will ask for your password)");
        let out = run_admin(&cmd, "Zapret needs your password to install its network engine.")?;
        for l in out.lines().filter(|l| !l.trim().is_empty()) {
            self.log(LogLevel::Info, LogSource::Service, l.to_string());
        }
        // The daemon needs a moment to open its socket.
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) {
            if zctl::status().is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        Err("The engine was installed but didn't start. See Logs.".into())
    }

    /// Prepare lists, push them and the strategy, make the daemon use it and start the datapath.
    fn activate(&self, strategy: &str) -> R<()> {
        self.activate_with(strategy, true)
    }

    /// `refresh`: re-fetch dynamic preset IPs (skipped between strategies during tests).
    fn activate_with(&self, strategy: &str, refresh: bool) -> R<()> {
        let _ = lists::ensure_user_lists(&self.root);
        if refresh {
            self.refresh_dynamic_ips();
        }
        self.sync_lists().map_err(|e| format!("Couldn't update lists: {e}"))?;
        let toml = self.app_toml(strategy)?;
        util::write_text(&self.staged_toml(), &toml).map_err(|e| e.to_string())?;

        let st = zctl::status().ok();
        let data = self.engine_data_dir(st.as_ref());
        if st.is_none() || self.push_files(&data, Some(&toml)).is_err() {
            // Not installed, not running, or installed by someone else (no write access): fix as root.
            self.run_setup(&data)?;
            let st = zctl::status().ok();
            let data = self.engine_data_dir(st.as_ref());
            self.push_files(&data, Some(&toml)).map_err(|e| format!("No access to the engine's files after setup: {e}"))?;
        }
        let u = zctl::use_strategy(APP_STRATEGY)?;
        if !u.unsupported.is_empty() {
            self.log(
                LogLevel::Warn,
                LogSource::Winws,
                format!("On macOS this strategy can't do: {} (those parts are skipped)", u.unsupported.join(", ")),
            );
        }
        for w in &u.warnings {
            self.log(LogLevel::Info, LogSource::Winws, w.clone());
        }
        let s = zctl::start()?;
        if !s.running {
            return Err(s.warnings.first().cloned().unwrap_or_else(|| "The engine didn't start the bypass. See Logs.".into()));
        }
        Ok(())
    }

    // ---------------- status ----------------

    pub fn status(&self) -> Status {
        let installed = Path::new(zctl::PLIST).exists();
        let st = zctl::status();
        let cfg_strategy = self.cfg.lock().unwrap().strategy.clone();
        let desired_on = self.cfg.lock().unwrap().desired_on;
        let mut error = None;
        let (service, datapath, running, installed_strategy, pending) = match &st {
            Ok(s) => {
                let pending = (|| {
                    if !s.running {
                        return Some(false);
                    }
                    if s.strategy != APP_STRATEGY {
                        return Some(cfg_strategy.is_some());
                    }
                    if self.cfg.lock().unwrap().restart_needed {
                        return Some(true);
                    }
                    let want = self.app_toml(cfg_strategy.as_deref()?).ok()?;
                    let data = self.engine_data_dir(Some(s));
                    let have = std::fs::read_to_string(data.join("strategies").join(format!("{APP_STRATEGY}.toml"))).ok()?;
                    Some(want != have)
                })()
                .unwrap_or(false);
                let strat = if s.strategy == APP_STRATEGY { cfg_strategy.clone() } else { Some(s.strategy.clone()) };
                if !s.running && desired_on == Some(true) {
                    error = Some(
                        s.warnings
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "The bypass stopped. Turn it on again or try another strategy.".into()),
                    );
                }
                (
                    ServiceState::Running,
                    if s.running { ServiceState::Running } else { ServiceState::Stopped },
                    s.running,
                    strat,
                    pending,
                )
            }
            Err(_) => {
                if installed && desired_on == Some(true) {
                    error = Some("The zapret engine isn't running. Turn the bypass on again to repair it.".into());
                }
                (
                    if installed { ServiceState::Stopped } else { ServiceState::NotInstalled },
                    ServiceState::NotInstalled,
                    false,
                    None,
                    false,
                )
            }
        };
        let bypass = if let Some(t) = *self.transition.lock().unwrap() {
            t
        } else if running {
            BypassState::On
        } else if error.is_some() {
            BypassState::Error
        } else {
            BypassState::Off
        };
        Status {
            bypass,
            mode: running.then_some(RunMode::Service),
            service,
            windivert: datapath,
            winws_running: running,
            installed_strategy,
            pending_restart: pending,
            error,
            is_admin: is_admin_user(),
            zapret_version: self.zapret_version(),
            app_version: self.app_version.clone(),
            root_dir: self.root.display().to_string(),
            platform: PLATFORM.into(),
            needs_install: !installed,
        }
    }

    // ---------------- control ----------------

    pub fn turn_on(&self) -> R<Status> {
        let _g = self.op_lock.lock().unwrap();
        let strategy = self.selected_strategy()?;
        self.set_transition(Some(BypassState::Starting));
        let res = self.activate(&strategy);
        self.set_transition(None);
        match res {
            Ok(()) => {
                let mut c = self.cfg.lock().unwrap();
                c.desired_on = Some(true);
                c.restart_needed = false;
                self.save_cfg(&c);
                drop(c);
                self.log(LogLevel::Info, LogSource::Service, format!("Bypass is on with strategy \"{strategy}\""));
                Ok(self.status())
            }
            Err(e) => {
                self.log(LogLevel::Error, LogSource::Service, format!("Couldn't turn on: {e}"));
                Err(e)
            }
        }
    }

    pub fn turn_off(&self) -> R<Status> {
        let _g = self.op_lock.lock().unwrap();
        self.set_transition(Some(BypassState::Stopping));
        let r = if zctl::status().is_ok() { zctl::stop().map(|_| ()) } else { Ok(()) };
        self.set_transition(None);
        match r {
            Ok(()) => {
                let mut c = self.cfg.lock().unwrap();
                c.desired_on = Some(false);
                self.save_cfg(&c);
                drop(c);
                self.log(LogLevel::Info, LogSource::Service, "Bypass is off");
                Ok(self.status())
            }
            Err(e) => {
                self.log(LogLevel::Error, LogSource::Service, format!("Couldn't turn off: {e}"));
                Err(e)
            }
        }
    }

    pub fn apply_changes(self: &Arc<Self>) -> R<Status> {
        if zctl::status().is_ok_and(|s| s.running) {
            self.turn_on()
        } else {
            Ok(self.status())
        }
    }

    /// Run a strategy without changing the saved one.
    pub fn try_strategy(self: &Arc<Self>, id: &str) -> R<Status> {
        let _g = self.op_lock.lock().unwrap();
        self.set_transition(Some(BypassState::Starting));
        let r = self.activate(id);
        self.set_transition(None);
        r.map(|_| self.status())
    }

    pub fn stop_try(&self) -> R<Status> {
        let _g = self.op_lock.lock().unwrap();
        if self.cfg.lock().unwrap().desired_on == Some(true) {
            let s = self.selected_strategy()?;
            self.activate(&s)?;
        } else if zctl::status().is_ok() {
            zctl::stop()?;
        }
        Ok(self.status())
    }

    /// The daemon keeps running when the app quits (that's the point).
    pub fn shutdown(&self) {
        self.test_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        self.learn_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Lists edited in the app: push them and let the daemon re-read them (no restart needed).
    pub(crate) fn lists_changed(&self) {
        let Ok(st) = zctl::status() else { return };
        let data = self.engine_data_dir(Some(&st));
        match self.push_files(&data, None) {
            Ok(true) if st.running => {
                if let Err(e) = zctl::reload() {
                    self.log(LogLevel::Warn, LogSource::Service, format!("The engine couldn't reload the lists: {e}"));
                }
            }
            Ok(_) => {}
            Err(_) => {
                // Installed outside the app: the next Turn on repairs access.
                let mut c = self.cfg.lock().unwrap();
                c.restart_needed = true;
                self.save_cfg(&c);
            }
        }
    }

    // ---------------- strategy tests ----------------

    pub(crate) fn tests_begin(&self) -> R<TestRestore> {
        let st = zctl::status().ok();
        Ok(TestRestore { was_running: st.is_some_and(|s| s.running) })
    }

    pub(crate) fn test_activate(&self, id: &str) -> R<TestRun> {
        self.activate_with(id, false)?;
        std::thread::sleep(Duration::from_millis(1500));
        Ok(TestRun)
    }

    pub(crate) fn test_deactivate(&self, _run: TestRun) {}

    pub(crate) fn tests_end(self: &Arc<Self>, r: TestRestore) {
        let res = if r.was_running {
            self.selected_strategy().and_then(|s| self.activate(&s))
        } else {
            self.selected_strategy()
                .and_then(|s| self.app_toml(&s))
                .and_then(|t| {
                    let st = zctl::status().ok();
                    let data = self.engine_data_dir(st.as_ref());
                    self.push_files(&data, Some(&t)).map_err(|e| e.to_string())?;
                    zctl::use_strategy(APP_STRATEGY)?;
                    zctl::stop().map(|_| ())
                })
        };
        if let Err(e) = res {
            self.log(LogLevel::Warn, LogSource::Service, format!("Couldn't restore the bypass after testing: {e}"));
        }
    }

    // ---------------- fakes, hosts ----------------

    pub fn get_fakes(&self) -> FakesInfo {
        FakesInfo { discord_udp: None, game_udp: None, options: vec![] }
    }

    pub fn set_fake(&self, _kind: &str, _name: &str) -> R<FakesInfo> {
        Err("Replacing fakes isn't available on macOS".into())
    }

    pub fn apply_hosts(&self) -> R<HostsInfo> {
        let h = zctl::hosts_apply()?;
        for w in h.warnings {
            self.log(LogLevel::Warn, LogSource::App, w);
        }
        self.log(LogLevel::Info, LogSource::App, format!("hosts updated ({} entries)", h.entries));
        Ok(self.check_hosts())
    }

    /// Remove the engine from this Mac (password prompt). Only removes what the app installed.
    pub fn uninstall_engine(&self) -> R<Status> {
        let script = self.res_dir.join("uninstall.sh");
        run_admin(
            &format!("/bin/sh {} {}", sh_quote(&script.display().to_string()), sh_quote(DEFAULT_DATA)),
            "Zapret needs your password to remove its network engine.",
        )?;
        let mut c = self.cfg.lock().unwrap();
        c.desired_on = Some(false);
        self.save_cfg(&c);
        drop(c);
        self.log(LogLevel::Info, LogSource::Service, "The zapret engine was removed from this Mac");
        Ok(self.status())
    }

    /// Daemon log lines (shown in Logs next to the app's own).
    pub fn engine_logs(&self, lines: usize) -> Vec<String> {
        zctl::log_tail(lines).unwrap_or_default()
    }
}

/// Open the app at login via a LaunchAgent (hidden in the menu bar).
pub(crate) fn platform_autostart(on: bool) -> R<()> {
    let home = std::env::var("HOME").map_err(|e| e.to_string())?;
    let path = PathBuf::from(home).join("Library/LaunchAgents/com.zapret.app.plist");
    if !on {
        let _ = std::fs::remove_file(&path);
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let xml_esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.zapret.app</string>
  <key>ProgramArguments</key>
  <array><string>{}</string><string>--minimized</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#,
        xml_esc(&exe.display().to_string())
    );
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, plist).map_err(|e| e.to_string())
}

/// Diagnostics: the daemon's own doctor, shown as app checks.
pub mod diag {
    use super::*;

    pub fn run(_e: &Engine) -> Vec<DiagnosticCheck> {
        let mut out = vec![DiagnosticCheck {
            id: "admin".into(),
            title: "Administrator account".into(),
            status: if is_admin_user() { CheckStatus::Ok } else { CheckStatus::Fail },
            detail: if is_admin_user() {
                "Zapret can control the engine without a password.".into()
            } else {
                "Your account isn't an administrator, so Zapret can't control the engine.".into()
            },
            fix_id: None,
            fix_label: None,
            link: None,
        }];
        match zctl::doctor(false) {
            Ok(d) => {
                let mut any_fix = false;
                for (i, c) in d.checks.iter().enumerate() {
                    let status = if c.ok {
                        CheckStatus::Ok
                    } else if c.severity == "error" {
                        CheckStatus::Fail
                    } else {
                        CheckStatus::Warn
                    };
                    let fixable = !c.ok && !c.fix.is_empty();
                    any_fix |= fixable;
                    let mut detail = c.detail.clone();
                    if !c.ok && !c.fix.is_empty() {
                        detail = format!("{detail} Fix: {}", c.fix).trim().to_string();
                    }
                    out.push(DiagnosticCheck {
                        id: format!("engine-{i}"),
                        title: c.name.clone(),
                        status,
                        detail,
                        fix_id: fixable.then(|| "repair".into()),
                        fix_label: fixable.then(|| "Repair".into()),
                        link: None,
                    });
                }
                let _ = any_fix;
            }
            Err(e) => out.push(DiagnosticCheck {
                id: "engine".into(),
                title: "zapret engine".into(),
                status: if Path::new(zctl::PLIST).exists() { CheckStatus::Fail } else { CheckStatus::Warn },
                detail: if Path::new(zctl::PLIST).exists() {
                    format!("Installed but not answering: {e}. Turning the bypass on repairs it.")
                } else {
                    "Not installed yet. The first Turn on installs it (asks for your password once).".into()
                },
                fix_id: None,
                fix_label: None,
                link: None,
            }),
        }
        out
    }

    pub fn apply_fix(e: &Engine, fix: &str) -> Result<(), String> {
        match fix {
            "repair" => {
                let d = zctl::doctor(true)?;
                for r in d.repaired {
                    e.log(LogLevel::Info, LogSource::Service, r);
                }
                Ok(())
            }
            _ => Err(format!("Unknown fix {fix}")),
        }
    }

    pub fn clear_discord_cache() -> Vec<String> {
        let home = std::env::var("HOME").unwrap_or_default();
        let mut out = Vec::new();
        let mut found = false;
        for (app, name, dir) in [
            ("Discord", "Discord", "discord"),
            ("Discord PTB", "Discord PTB", "discordptb"),
            ("Discord Canary", "Discord Canary", "discordcanary"),
        ] {
            let base = Path::new(&home).join("Library/Application Support").join(dir);
            if !base.exists() {
                continue;
            }
            found = true;
            let running = Command::new("/usr/bin/pgrep").args(["-x", app]).output().is_ok_and(|o| o.status.success());
            if running {
                let _ = Command::new("/usr/bin/pkill").args(["-x", app]).status();
                out.push(format!("{name} was closed"));
                std::thread::sleep(Duration::from_millis(800));
            }
            for sub in ["Cache", "Code Cache", "GPUCache"] {
                let p = base.join(sub);
                if p.exists() {
                    match std::fs::remove_dir_all(&p) {
                        Ok(()) => out.push(format!("Cleared {name} {sub}")),
                        Err(e) => out.push(format!("Couldn't clear {name} {sub}: {e}")),
                    }
                }
            }
        }
        if !found {
            out.push("Discord isn't installed for this user".into());
        }
        out
    }
}
