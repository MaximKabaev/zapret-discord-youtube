//! Port of service.bat :service_diagnostics, returning structured checks with fix actions.
use crate::model::{CheckStatus, DiagnosticCheck, LogLevel, LogSource, ServiceState};
use crate::{sys, util, Engine};

fn check(id: &str, title: &str, status: CheckStatus, detail: impl Into<String>) -> DiagnosticCheck {
    DiagnosticCheck {
        id: id.into(),
        title: title.into(),
        status,
        detail: detail.into(),
        fix_id: None,
        fix_label: None,
        link: None,
    }
}

fn with_fix(mut c: DiagnosticCheck, fix: &str, label: &str) -> DiagnosticCheck {
    c.fix_id = Some(fix.into());
    c.fix_label = Some(label.into());
    c
}

fn with_link(mut c: DiagnosticCheck, link: &str) -> DiagnosticCheck {
    c.link = Some(link.into());
    c
}

const CONFLICTING: [&str; 4] = ["GoodbyeDPI", "discordfix_zapret", "winws1", "winws2"];

pub fn run(e: &Engine) -> Vec<DiagnosticCheck> {
    let mut v = Vec::new();
    let active = sys::list_services(true);
    let any_active = |needle: &[&str]| -> Vec<String> {
        active
            .iter()
            .filter(|(n, d)| {
                let hay = format!("{n} {d}").to_ascii_lowercase();
                needle.iter().all(|x| hay.contains(&x.to_ascii_lowercase()))
            })
            .map(|(n, _)| n.clone())
            .collect()
    };

    // admin
    v.push(if sys::is_admin() {
        check("admin", "Administrator rights", CheckStatus::Ok, "The app runs as administrator.")
    } else {
        check("admin", "Administrator rights", CheckStatus::Fail, "Zapret needs administrator rights. Restart the app with “Run as administrator”.")
    });

    // BFE
    v.push(if sys::service_state("BFE") == ServiceState::Running {
        check("bfe", "Base Filtering Engine", CheckStatus::Ok, "Windows filtering service is running.")
    } else {
        with_fix(
            check("bfe", "Base Filtering Engine", CheckStatus::Fail, "The Base Filtering Engine service isn't running. Zapret can't work without it."),
            "start_bfe",
            "Start it",
        )
    });

    // winws2 / WinDivert files
    let bin = e.bin_dir();
    let has_sys = std::fs::read_dir(&bin)
        .map(|rd| rd.filter_map(|x| x.ok()).any(|x| x.path().extension().is_some_and(|s| s.eq_ignore_ascii_case("sys"))))
        .unwrap_or(false);
    v.push(if has_sys && bin.join("winws2.exe").exists() {
        check("files", "Zapret files", CheckStatus::Ok, "winws2.exe and the WinDivert driver are in place.")
    } else {
        check(
            "files",
            "Zapret files",
            CheckStatus::Fail,
            "winws2.exe or WinDivert64.sys is missing from the bin folder. Your antivirus probably quarantined it: restore it and add the folder to exclusions.",
        )
    });

    // proxy
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings").ok();
        let on: u32 = k.as_ref().and_then(|k| k.get_value("ProxyEnable").ok()).unwrap_or(0);
        let server: String = k.as_ref().and_then(|k| k.get_value("ProxyServer").ok()).unwrap_or_default();
        v.push(if on == 1 {
            check("proxy", "System proxy", CheckStatus::Warn, format!("A system proxy is on ({server}). Make sure it's valid, or turn it off if you don't use one."))
        } else {
            check("proxy", "System proxy", CheckStatus::Ok, "No system proxy.")
        });
    }

    // TCP timestamps (netsh output may be localized; only judge when we can read it)
    if let Ok(o) = sys::run_hidden("netsh", &["interface", "tcp", "show", "global"]) {
        let t = sys::output_text(&o).to_ascii_lowercase();
        if let Some(line) = t.lines().find(|l| l.contains("timestamps")) {
            v.push(if line.contains("enabled") {
                check("tcp_ts", "TCP timestamps", CheckStatus::Ok, "TCP timestamps are on.")
            } else {
                with_fix(
                    check("tcp_ts", "TCP timestamps", CheckStatus::Warn, "TCP timestamps are off; some strategies need them."),
                    "enable_tcp_ts",
                    "Turn on",
                )
            });
        }
    }

    // known conflicting software
    let adguard = sys::process_running(&["AdguardSvc.exe"]);
    v.push(if adguard {
        with_link(
            check("adguard", "AdGuard", CheckStatus::Fail, "AdGuard is running. It can break Discord while zapret is on."),
            "https://github.com/Flowseal/zapret-discord-youtube/issues/417",
        )
    } else {
        check("adguard", "AdGuard", CheckStatus::Ok, "Not running.")
    });

    let killer = any_active(&["killer"]);
    v.push(if killer.is_empty() {
        check("killer", "Killer network software", CheckStatus::Ok, "Not found.")
    } else {
        with_link(
            check("killer", "Killer network software", CheckStatus::Fail, format!("Found {}: Killer conflicts with zapret. Uninstall it or disable its services.", killer.join(", "))),
            "https://github.com/Flowseal/zapret-discord-youtube/issues/2512#issuecomment-2821119513",
        )
    });

    let intel = any_active(&["intel", "connectivity", "network"]);
    v.push(if intel.is_empty() {
        check("intel", "Intel Connectivity Network Service", CheckStatus::Ok, "Not found.")
    } else {
        with_link(
            check("intel", "Intel Connectivity Network Service", CheckStatus::Fail, "It conflicts with zapret. Disable or uninstall it."),
            "https://github.com/ValdikSS/GoodbyeDPI/issues/541#issuecomment-2661670982",
        )
    });

    let checkpoint: Vec<String> = any_active(&["TracSrvWrapper"]).into_iter().chain(any_active(&["EPWD"])).collect();
    v.push(if checkpoint.is_empty() {
        check("checkpoint", "Check Point", CheckStatus::Ok, "Not found.")
    } else {
        check("checkpoint", "Check Point", CheckStatus::Fail, "Check Point services conflict with zapret. Try uninstalling Check Point.")
    });

    let smartbyte = any_active(&["SmartByte"]);
    v.push(if smartbyte.is_empty() {
        check("smartbyte", "SmartByte", CheckStatus::Ok, "Not found.")
    } else {
        check("smartbyte", "SmartByte", CheckStatus::Fail, "SmartByte conflicts with zapret. Uninstall it or disable it in services.msc.")
    });

    // VPN
    let vpns: Vec<String> = active
        .iter()
        .filter(|(n, d)| {
            let h = format!("{n} {d}").to_ascii_lowercase();
            (h.contains("vpn") || h.contains("happservice")) && !h.contains("rasman") && !h.contains("sstpsvc")
        })
        .map(|(n, d)| if d.is_empty() { n.clone() } else { d.clone() })
        .collect();
    v.push(if vpns.is_empty() {
        check("vpn", "VPN", CheckStatus::Ok, "No VPN services running.")
    } else {
        check("vpn", "VPN", CheckStatus::Warn, format!("VPN services are running ({}). Some VPNs conflict with zapret; turn them off if something doesn't work.", vpns.join(", ")))
    });

    // install path
    let root = e.root.display().to_string();
    let cyr = root.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c));
    v.push(if cyr {
        check("path", "Folder path", CheckStatus::Warn, format!("The zapret folder path has Cyrillic letters ({root}). If the bypass doesn't work, move it to e.g. C:\\zapret."))
    } else {
        check("path", "Folder path", CheckStatus::Ok, root.clone())
    });
    if let Ok(od) = std::env::var("OneDrive") {
        if !od.is_empty() && root.to_ascii_lowercase().starts_with(&od.to_ascii_lowercase()) {
            v.push(check("onedrive", "OneDrive", CheckStatus::Fail, "Zapret is inside a OneDrive folder. Move it to e.g. C:\\zapret."));
        }
    }

    // Secure DNS (DoH configured on any interface)
    #[cfg(windows)]
    {
        v.push(if doh_configured() {
            check("dns", "Secure DNS", CheckStatus::Ok, "Encrypted DNS is set up in Windows.")
        } else {
            with_link(
                check(
                    "dns",
                    "Secure DNS",
                    CheckStatus::Warn,
                    "Turn on secure DNS (DNS over HTTPS) in your browser or in Windows 11 settings, with a provider other than the default. Without it YouTube may say “no internet”.",
                ),
                "https://remontka.pro/dns-over-https-windows-11/",
            )
        });
    }

    // hosts entries for YouTube
    let hosts = util::read_text(&crate::hosts_path()).unwrap_or_default().to_ascii_lowercase();
    let yt_in_hosts = hosts.lines().any(|l| {
        let l = l.trim();
        !l.starts_with('#') && (l.contains("youtube.com") || l.contains("youtu.be"))
    });
    if yt_in_hosts {
        v.push(check("hosts_yt", "hosts file", CheckStatus::Warn, "Your hosts file has entries for youtube.com / youtu.be. They can break YouTube."));
    }

    // WinDivert left behind
    let wd = sys::service_state("WinDivert");
    if !sys::winws_running() && matches!(wd, ServiceState::Running | ServiceState::StopPending) {
        v.push(with_fix(
            check("windivert", "WinDivert driver", CheckStatus::Warn, "WinDivert is loaded but zapret isn't running. Another bypass tool may be using it."),
            "remove_windivert",
            "Remove WinDivert",
        ));
    }

    // conflicting bypass services
    let found: Vec<&str> = CONFLICTING.iter().copied().filter(|s| sys::service_state(s) != ServiceState::NotInstalled).collect();
    v.push(if found.is_empty() {
        check("conflicts", "Other bypass tools", CheckStatus::Ok, "No conflicting services.")
    } else {
        with_fix(
            check("conflicts", "Other bypass tools", CheckStatus::Fail, format!("Conflicting bypass services found: {}.", found.join(", "))),
            "remove_conflicts",
            "Remove them",
        )
    });

    v
}

#[cfg(windows)]
fn doh_configured() -> bool {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    fn walk(k: &RegKey, depth: u32) -> bool {
        if k.get_value::<u64, _>("DohFlags").map(|v| v > 0).unwrap_or(false) || k.get_value::<u32, _>("DohFlags").map(|v| v > 0).unwrap_or(false) {
            return true;
        }
        if depth > 4 {
            return false;
        }
        k.enum_keys().filter_map(|n| n.ok()).any(|n| k.open_subkey(&n).map(|s| walk(&s, depth + 1)).unwrap_or(false))
    }
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"System\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters")
        .map(|k| walk(&k, 0))
        .unwrap_or(false)
}

pub fn apply_fix(e: &Engine, fix: &str) -> Result<(), String> {
    match fix {
        "start_bfe" => sys::start_service("BFE")?,
        "enable_tcp_ts" => sys::enable_tcp_timestamps(),
        "remove_windivert" => {
            for wd in ["WinDivert", "WinDivert14"] {
                let _ = sys::stop_service(wd, 5000);
                let _ = sys::delete_service(wd);
            }
        }
        "remove_conflicts" => {
            for s in CONFLICTING {
                if sys::service_state(s) != ServiceState::NotInstalled {
                    let _ = sys::stop_service(s, 8000);
                    sys::delete_service(s)?;
                    e.log(LogLevel::Info, LogSource::App, format!("Removed conflicting service {s}"));
                }
            }
            for wd in ["WinDivert", "WinDivert14"] {
                let _ = sys::stop_service(wd, 5000);
                let _ = sys::delete_service(wd);
            }
        }
        other => return Err(format!("Unknown fix {other}")),
    }
    Ok(())
}

/// Port of :clear_discord_cache for Stable/PTB/Canary/Development.
pub fn clear_discord_cache() -> Vec<String> {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let mut out = Vec::new();
    let mut found = false;
    for (exe, name, dir) in [
        ("Discord.exe", "Discord", "discord"),
        ("DiscordPTB.exe", "Discord PTB", "discordptb"),
        ("DiscordCanary.exe", "Discord Canary", "discordcanary"),
        ("DiscordDevelopment.exe", "Discord Development", "discorddevelopment"),
    ] {
        let base = std::path::Path::new(&appdata).join(dir);
        if !base.exists() {
            continue;
        }
        found = true;
        if sys::process_running(&[exe]) {
            sys::kill_processes(&[exe]);
            out.push(format!("{name} was closed"));
            std::thread::sleep(std::time::Duration::from_millis(800));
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
