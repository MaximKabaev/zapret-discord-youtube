//! "Learn from a running app": watch which servers a process talks to (TCP table via netstat)
//! and match them against the Windows DNS cache to suggest domains and IPs.
use crate::model::*;
use crate::{lists, sys, Engine};
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SKIP: &[&str] = &[
    "system", "registry", "idle", "smss.exe", "csrss.exe", "wininit.exe", "services.exe", "lsass.exe", "svchost.exe", "winlogon.exe",
    "fontdrvhost.exe", "dwm.exe", "conhost.exe", "dllhost.exe", "runtimebroker.exe", "sihost.exe", "ctfmon.exe", "taskhostw.exe",
    "wmiprvse.exe", "searchhost.exe", "searchindexer.exe", "startmenuexperiencehost.exe", "textinputhost.exe", "shellexperiencehost.exe",
    "spoolsv.exe", "msmpeng.exe", "nissrv.exe", "securityhealthservice.exe", "securityhealthsystray.exe", "audiodg.exe", "winws2.exe",
    "winws.exe", "lsaiso.exe", "memory compression", "secure system", "smartscreen.exe", "sgrmbroker.exe", "useroobebroker.exe",
    "applicationframehost.exe", "systemsettings.exe", "widgets.exe", "widgetservice.exe", "phoneexperiencehost.exe", "crossdeviceresume.exe",
    "backgroundtaskhost.exe", "compattelrunner.exe", "wudfhost.exe", "sppsvc.exe", "tailscaled.exe", "sshd.exe", "cmd.exe", "powershell.exe",
    "netstat.exe", "curl.exe", "msedgewebview2.exe",
    // macOS
    "kernel_task", "launchd", "windowserver", "loginwindow", "mds", "mds_stores", "mdworker_shared", "cfprefsd", "distnoted",
    "trustd", "syspolicyd", "zapretd", "zaprctl", "lsof", "curl", "finder", "dock", "systemuiserver", "controlcenter",
    "notificationcenter", "spotlight", "coreaudiod", "bluetoothd", "airportd", "configd", "mdnsresponder", "rapportd", "sharingd",
];

pub fn list_processes() -> Vec<RunningProcess> {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let me = std::process::id();
    let mut by_name: BTreeMap<String, RunningProcess> = BTreeMap::new();
    for (pid, p) in sys.processes() {
        let name = p.name().to_string_lossy().to_string();
        let lname = name.to_ascii_lowercase();
        if pid.as_u32() <= 4 || pid.as_u32() == me || SKIP.contains(&lname.as_str()) || lname.starts_with("zapret") {
            continue;
        }
        by_name.entry(lname).or_insert(RunningProcess { pid: pid.as_u32(), name, title: None });
    }
    let mut v: Vec<_> = by_name.into_values().collect();
    v.sort_by_key(|p| p.name.to_ascii_lowercase());
    v
}

fn pids_named(name: &str) -> BTreeSet<u32> {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes()
        .iter()
        .filter(|(_, p)| p.name().to_string_lossy().eq_ignore_ascii_case(name))
        .map(|(pid, _)| pid.as_u32())
        .collect()
}

fn public_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_multicast() || v.octets()[0] == 100 && (v.octets()[1] & 0xC0) == 64),
        IpAddr::V6(v) => !(v.is_loopback() || v.is_unspecified() || v.is_multicast() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80),
    }
}

/// Parse `netstat -ano -p TCP` rows: proto, local, remote, state, pid.
pub fn parse_netstat(text: &str, pids: &BTreeSet<u32>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in text.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 5 || !f[0].eq_ignore_ascii_case("TCP") {
            continue;
        }
        let Ok(pid) = f[f.len() - 1].parse::<u32>() else { continue };
        if !pids.contains(&pid) {
            continue;
        }
        let remote = f[2];
        let host = match remote.rsplit_once(':') {
            Some((h, _)) => h.trim_start_matches('[').trim_end_matches(']'),
            None => continue,
        };
        let host = host.split('%').next().unwrap_or(host);
        if let Ok(ip) = host.parse::<IpAddr>() {
            if public_ip(&ip) {
                out.insert(ip.to_string());
            }
        }
    }
    out
}

/// Remote public IPs the given processes are connected to.
#[cfg(not(target_os = "macos"))]
fn connections(pids: &BTreeSet<u32>) -> BTreeSet<String> {
    let mut ips = BTreeSet::new();
    for proto in ["TCP", "TCPv6"] {
        if let Ok(o) = sys::run_hidden("netstat", &["-ano", "-p", proto]) {
            ips.extend(parse_netstat(&crate::util::decode(&o.stdout), pids));
        }
    }
    ips
}

#[cfg(target_os = "macos")]
fn connections(pids: &BTreeSet<u32>) -> BTreeSet<String> {
    if pids.is_empty() {
        return BTreeSet::new();
    }
    let list: Vec<String> = pids.iter().map(u32::to_string).collect();
    let Ok(o) = sys::run_hidden("/usr/sbin/lsof", &["-nP", "-a", "-i", "-p", &list.join(",")]) else {
        return BTreeSet::new();
    };
    parse_lsof(&crate::util::decode(&o.stdout))
}

/// Parse `lsof -nP -i` rows: the NAME column is `local->remote:port` for connected sockets.
pub fn parse_lsof(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in text.lines().skip(1) {
        let Some(name) = l.split_whitespace().find(|f| f.contains("->")) else { continue };
        let remote = name.split("->").nth(1).unwrap_or("");
        let host = match remote.rsplit_once(':') {
            Some((h, _)) => h.trim_start_matches('[').trim_end_matches(']'),
            None => continue,
        };
        if let Ok(ip) = host.parse::<IpAddr>() {
            if public_ip(&ip) {
                out.insert(ip.to_string());
            }
        }
    }
    out
}

/// DNS cache as name -> IPs. macOS doesn't expose its resolver cache, so only IPs are learned there.
#[cfg(target_os = "macos")]
fn dns_cache() -> BTreeMap<String, BTreeSet<String>> {
    BTreeMap::new()
}

/// DNS cache as name -> IPs.
#[cfg(not(target_os = "macos"))]
fn dns_cache() -> BTreeMap<String, BTreeSet<String>> {
    let mut m: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Ok(o) = sys::run_hidden(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", "Get-DnsClientCache | ForEach-Object { $_.Entry + '|' + $_.Data }"],
    ) else {
        return m;
    };
    for l in crate::util::decode(&o.stdout).lines() {
        if let Some((name, data)) = l.trim().split_once('|') {
            if data.parse::<IpAddr>().is_ok() {
                m.entry(name.to_ascii_lowercase()).or_default().insert(data.to_string());
            }
        }
    }
    m
}

/// Collapse a host name to the domain worth adding (zapret lists cover subdomains).
pub fn base_domain(host: &str) -> String {
    let labels: Vec<&str> = host.trim_end_matches('.').split('.').collect();
    if labels.len() <= 2 {
        return labels.join(".");
    }
    let n = labels.len();
    let sld = labels[n - 2];
    let take = if labels[n - 1].len() == 2 && ["co", "com", "net", "org", "gov", "edu", "ac"].contains(&sld) { 3 } else { 2 };
    labels[n - take..].join(".")
}

pub fn start(e: &Arc<Engine>, pid: u32, seconds: u32) -> Result<(), String> {
    let name = {
        let mut s = sysinfo::System::new();
        s.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        s.process(sysinfo::Pid::from_u32(pid)).map(|p| p.name().to_string_lossy().to_string()).ok_or("That app is no longer running")?
    };
    {
        let mut l = e.learn.lock().unwrap();
        if l.running {
            return Err("Already watching an app".into());
        }
        *l = LearnProgress { running: true, process_name: Some(name.clone()), seconds_left: seconds, ..Default::default() };
    }
    e.learn_cancel.store(false, Ordering::SeqCst);
    let e = Arc::clone(e);
    std::thread::spawn(move || {
        let started = Instant::now();
        let total = Duration::from_secs(seconds.clamp(10, 600) as u64);
        let mut ips: BTreeSet<String> = BTreeSet::new();
        let mut dns: BTreeMap<String, BTreeSet<String>> = dns_cache();
        let mut last_dns = Instant::now();
        loop {
            let pids = pids_named(&name);
            ips.extend(connections(&pids));
            if last_dns.elapsed() > Duration::from_secs(6) {
                for (k, v) in dns_cache() {
                    dns.entry(k).or_default().extend(v);
                }
                last_dns = Instant::now();
            }
            let left = total.saturating_sub(started.elapsed()).as_secs() as u32;
            publish(&e, &name, left, &ips, &dns, true);
            if left == 0 || e.learn_cancel.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        for (k, v) in dns_cache() {
            dns.entry(k).or_default().extend(v);
        }
        publish(&e, &name, 0, &ips, &dns, false);
    });
    Ok(())
}

fn publish(e: &Engine, name: &str, left: u32, ips: &BTreeSet<String>, dns: &BTreeMap<String, BTreeSet<String>>, running: bool) {
    let domains: BTreeSet<String> = dns
        .iter()
        .filter(|(_, v)| v.iter().any(|ip| ips.contains(ip)))
        .map(|(k, _)| base_domain(k))
        .collect();
    let covered = |v: &str, kind: &str| {
        let p = e.parse_entries(v);
        let _ = kind;
        p.first().is_some_and(|x| x.already_covered)
    };
    let p = LearnProgress {
        running,
        process_name: Some(name.to_string()),
        seconds_left: left,
        domains: domains.iter().map(|d| LearnItem { value: d.clone(), already_covered: covered(d, "d") }).collect(),
        ips: ips.iter().map(|i| LearnItem { value: i.clone(), already_covered: covered(i, "i") || lists::parse_ip_or_cidr(i).is_none() }).collect(),
        error: None,
    };
    *e.learn.lock().unwrap() = p.clone();
    e.emit("learn-progress", &p);
}

pub fn stop(e: &Engine) {
    e.learn_cancel.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsof_rows() {
        let t = "COMMAND PID USER FD TYPE DEVICE SIZE/OFF NODE NAME\nDiscord 501 me 30u IPv4 0x1 0t0 TCP 192.168.1.5:50123->162.159.135.232:443 (ESTABLISHED)\nDiscord 501 me 31u IPv6 0x2 0t0 TCP [fd00::2]:50124->[2606:4700::6810:1]:443 (ESTABLISHED)\nDiscord 501 me 32u IPv4 0x3 0t0 UDP *:5353\nDiscord 501 me 33u IPv4 0x4 0t0 TCP 192.168.1.5:50125->10.0.0.1:443 (ESTABLISHED)\n";
        let ips = parse_lsof(t);
        assert!(ips.contains("162.159.135.232"));
        assert!(ips.contains("2606:4700::6810:1"));
        assert_eq!(ips.len(), 2);
    }

    #[test]
    fn netstat_rows() {
        let t = "\r\nActive Connections\r\n\r\n  Proto  Local Address          Foreign Address        State           PID\r\n  TCP    192.168.1.5:50123      34.120.1.2:443         ESTABLISHED     4242\r\n  TCP    192.168.1.5:50124      10.0.0.1:443           ESTABLISHED     4242\r\n  TCP    192.168.1.5:50125      8.8.8.8:443            ESTABLISHED     1\r\n  TCP    [2a00::1]:5000         [2606:4700::1111]:443  ESTABLISHED     4242\r\n";
        let pids = [4242u32].into_iter().collect();
        let v: Vec<_> = parse_netstat(t, &pids).into_iter().collect();
        assert_eq!(v, vec!["2606:4700::1111", "34.120.1.2"]);
    }

    #[test]
    fn base_domains() {
        assert_eq!(base_domain("live.wardogs.bulkhead.pragmaengine.com"), "pragmaengine.com");
        assert_eq!(base_domain("api.foo.co.uk"), "foo.co.uk");
        assert_eq!(base_domain("github.com"), "github.com");
    }
}
