//! Windows engine: the "zapret" service running winws2.exe, exactly like service.bat.
//! Also compiled on Linux (with stubbed system calls) so the core is testable in CI.
use crate::model::*;
use crate::strategy::{self, ArgContext, StrategyDef};
use crate::{lists, net, settings, sys, util, Engine, ManualRun, R};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

pub const PLATFORM: &str = "windows";

impl Engine {
    pub(crate) fn platform_init(&self) {
        // First run: adopt the strategy the user installed with service.bat.
        let mut c = self.cfg.lock().unwrap();
        if c.strategy.is_none() {
            c.strategy = sys::installed_strategy();
            let _ = settings::save_config(&self.root, &c);
        }
    }

    /// winws2 re-reads hostlists and ipsets when the files change, so nothing to do.
    pub(crate) fn lists_changed(&self) {}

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

    pub fn strategy_defs(&self) -> Vec<StrategyDef> {
        strategy::discover(&self.root)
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
            platform: PLATFORM.into(),
            needs_install: false,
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
pub(crate) fn platform_autostart(on: bool) -> R<()> {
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

/// What to put back after strategy tests.
pub struct TestRestore {
    service_was_running: bool,
    manual_prev: Option<String>,
}

/// One strategy under test: a winws2 process.
pub struct TestRun {
    child: Child,
}

impl Engine {
    pub(crate) fn tests_begin(&self) -> R<TestRestore> {
        let service_was_running = sys::service_state(sys::SERVICE_NAME) == ServiceState::Running;
        let manual_prev = self.manual.lock().unwrap().as_ref().map(|m| m.strategy.clone());
        if let Some(mut m) = self.manual.lock().unwrap().take() {
            let _ = m.child.kill();
            let _ = m.child.wait();
        }
        if service_was_running {
            self.log(LogLevel::Info, LogSource::App, "Pausing the zapret service while testing");
            sys::stop_service(sys::SERVICE_NAME, 10000)?;
        }
        sys::kill_winws();
        Ok(TestRestore { service_was_running, manual_prev })
    }

    pub(crate) fn test_activate(&self, id: &str) -> R<TestRun> {
        sys::kill_winws();
        let args = self.effective_args(id, true)?;
        let mut child = sys::spawn_winws(&self.bin_dir(), &args).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(1500));
        if let Ok(Some(_)) = child.try_wait() {
            let mut s = String::new();
            if let Some(mut out) = child.stderr.take() {
                use std::io::Read;
                let _ = out.read_to_string(&mut s);
            }
            return Err(s.trim().to_string());
        }
        Ok(TestRun { child })
    }

    pub(crate) fn test_deactivate(&self, mut run: TestRun) {
        let _ = run.child.kill();
        let _ = run.child.wait();
        sys::kill_winws();
        std::thread::sleep(Duration::from_millis(300));
    }

    pub(crate) fn tests_end(self: &Arc<Self>, r: TestRestore) {
        sys::kill_winws();
        if r.service_was_running {
            if let Err(err) = sys::start_service(sys::SERVICE_NAME) {
                self.log(LogLevel::Warn, LogSource::Service, format!("Couldn't resume the service: {err}"));
            }
        } else if let Some(s) = r.manual_prev {
            let _ = self.start_manual(&s);
        }
    }
}
