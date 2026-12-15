//! Native port of `utils/test zapret.ps1` (standard mode): run each strategy, curl the
//! targets from utils/targets.txt, and turn results into verdicts + a ranking.
use crate::model::*;
use crate::{sys, util, Engine};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct Target {
    pub group: String,
    pub name: String,
    pub url: String,
}

/// Parse targets.txt: `### Group` headers, `Key = "https://..."` lines. PING-only lines are skipped.
pub fn parse_targets(text: &str) -> Vec<Target> {
    let mut group = "Other".to_string();
    let mut out = Vec::new();
    for l in text.lines() {
        let t = l.trim();
        if let Some(g) = t.strip_prefix("###") {
            group = g.trim().to_string();
            continue;
        }
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((k, v)) = t.split_once('=') else { continue };
        let v = v.trim().trim_matches('"').trim();
        if v.starts_with("http://") || v.starts_with("https://") {
            out.push(Target { group: group.clone(), name: k.trim().to_string(), url: v.to_string() });
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tok {
    Ok,
    Err,
    Unsup,
}

#[cfg(windows)]
const CURL: &str = "curl.exe";
#[cfg(not(windows))]
const CURL: &str = "curl";
#[cfg(windows)]
const NULL_DEV: &str = "NUL";
#[cfg(not(windows))]
const NULL_DEV: &str = "/dev/null";

fn curl_check(url: &str, extra: &[&str], timeout: u32) -> Tok {
    let t = timeout.to_string();
    let ct = timeout.min(2).to_string();
    let mut args: Vec<&str> = vec!["-q", "--noproxy", "*", "-I", "-s", "-m", &t, "--connect-timeout", &ct, "-o", NULL_DEV, "-w", "%{http_code}", "--show-error"];
    args.extend_from_slice(extra);
    args.push(url);
    let Ok(o) = sys::run_hidden(CURL, &args) else { return Tok::Err };
    let err = util::decode(&o.stderr).to_ascii_lowercase();
    if ["could not resolve host", "certificate", "self signed", "self-signed", "unable to get local issuer"].iter().any(|s| err.contains(s)) {
        return Tok::Err;
    }
    let code = o.status.code().unwrap_or(-1);
    // macOS: exit 4 = this curl build lacks the option. A reset during the handshake (also exit 35)
    // is the provider blocking the site, not a missing TLS version.
    #[cfg(target_os = "macos")]
    if code == 4 {
        return Tok::Unsup;
    } else if code == 35 && ["reset", "syscall"].iter().any(|s| err.contains(s)) {
        return Tok::Err;
    }
    if code == 35 || ["does not support", "not supported", "unsupported", "unrecognized option", "unknown option"].iter().any(|s| err.contains(s)) {
        return Tok::Unsup;
    }
    if o.status.success() {
        Tok::Ok
    } else {
        Tok::Err
    }
}

#[cfg(not(target_os = "macos"))]
const TESTS: &[&[&str]] = &[&["--http1.1"], &["--tlsv1.2", "--tls-max", "1.2"], &["--tlsv1.3", "--tls-max", "1.3"]];
/// Apple's curl can't do TLS 1.3; `tls13_check` covers it.
#[cfg(target_os = "macos")]
const TESTS: &[&[&str]] = &[&["--http1.1"], &["--tlsv1.2", "--tls-max", "1.2"]];

/// HEAD request over TLS 1.3 only. Any HTTP answer counts as reachable, like curl.
#[cfg(not(windows))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn tls13_check(url: &str, timeout: u32) -> Tok {
    use std::time::Duration;
    #[allow(deprecated)] // no post-quantum key exchange: fine for a reachability check
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let Ok(b) = rustls::ClientConfig::builder_with_provider(provider).with_protocol_versions(&[&rustls::version::TLS13]) else {
        return Tok::Unsup;
    };
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let cfg = b.with_root_certificates(roots).with_no_client_auth();
    let agent = ureq::AgentBuilder::new()
        .tls_config(Arc::new(cfg))
        .try_proxy_from_env(false)
        .redirects(0)
        .timeout_connect(Duration::from_secs(timeout.min(2).into()))
        .timeout(Duration::from_secs(timeout.into()))
        .build();
    match agent.head(url).call() {
        Ok(_) | Err(ureq::Error::Status(..)) => Tok::Ok,
        Err(e) if e.to_string().contains("ProtocolVersion") => Tok::Unsup,
        Err(_) => Tok::Err,
    }
}

fn check_url(url: &str, timeout: u32) -> Vec<Tok> {
    #[allow(unused_mut)]
    let mut toks: Vec<Tok> = TESTS.iter().map(|x| curl_check(url, x, timeout)).collect();
    #[cfg(target_os = "macos")]
    toks.push(tls13_check(url, timeout));
    toks
}

/// Run all checks for the targets in parallel. Returns (group, tokens) per target.
fn check_targets(targets: &[Target], timeout: u32, cancel: &std::sync::atomic::AtomicBool) -> Vec<(String, Vec<Tok>)> {
    let results = Arc::new(Mutex::new(Vec::new()));
    let queue = Arc::new(Mutex::new(targets.to_vec()));
    let workers = 12.min(targets.len().max(1));
    std::thread::scope(|s| {
        for _ in 0..workers {
            let (q, r) = (Arc::clone(&queue), Arc::clone(&results));
            s.spawn(move || loop {
                if cancel.load(Ordering::SeqCst) {
                    break;
                }
                let Some(t) = q.lock().unwrap().pop() else { break };
                let toks = check_url(&t.url, timeout);
                r.lock().unwrap().push((t.group.clone(), toks));
            });
        }
    });
    Arc::try_unwrap(results).map(|m| m.into_inner().unwrap()).unwrap_or_default()
}

pub fn summarize(strategy_id: &str, per_target: &[(String, Vec<Tok>)]) -> StrategyTestResult {
    let mut groups: Vec<String> = Vec::new();
    for (g, _) in per_target {
        if !groups.contains(g) {
            groups.push(g.clone());
        }
    }
    let mut ok = 0usize;
    let mut total = 0usize;
    let services: Vec<ServiceCheck> = groups
        .iter()
        .map(|g| {
            let toks: Vec<Tok> = per_target.iter().filter(|(x, _)| x == g).flat_map(|(_, t)| t.iter().copied()).filter(|t| *t != Tok::Unsup).collect();
            let gok = toks.iter().filter(|t| **t == Tok::Ok).count();
            ok += gok;
            total += toks.len();
            let result = if !toks.is_empty() && gok == toks.len() {
                ServiceResult::Ok
            } else if gok > 0 {
                ServiceResult::Partial
            } else {
                ServiceResult::Fail
            };
            ServiceCheck { name: g.clone(), result }
        })
        .collect();
    let score = if total == 0 { 0.0 } else { ok as f64 / total as f64 };
    let verdict = if !services.is_empty() && services.iter().all(|s| s.result == ServiceResult::Ok) {
        Verdict::Works
    } else if score < 0.34 {
        Verdict::Fails
    } else {
        Verdict::Partial
    };
    StrategyTestResult { strategy_id: strategy_id.into(), tested_at: util::now_iso(), verdict, score, services }
}

pub fn start(e: &Arc<Engine>, opts: TestRunOptions) -> Result<(), String> {
    if opts.kind == TestKind::Dpi {
        return Err("DPI checker tests aren't available in the app yet. Use the standard test, or run service.bat → Run Tests → DPI checkers.".into());
    }
    {
        let mut p = e.test.lock().unwrap();
        if p.running {
            return Err("Tests are already running".into());
        }
        *p = TestProgress { running: true, kind: opts.kind, ..Default::default() };
    }
    e.test_cancel.store(false, Ordering::SeqCst);
    let e = Arc::clone(e);
    std::thread::spawn(move || {
        let r = run(&e, &opts);
        let mut p = e.test.lock().unwrap();
        p.running = false;
        p.current_strategy_id = None;
        if let Err(err) = r {
            p.error = Some(err.clone());
            drop(p);
            e.log(LogLevel::Error, LogSource::App, format!("Tests stopped: {err}"));
        } else {
            drop(p);
        }
        let snap = e.test.lock().unwrap().clone();
        e.emit("test-progress", &snap);
        e.emit_status();
    });
    Ok(())
}

fn run(e: &Arc<Engine>, opts: &TestRunOptions) -> Result<(), String> {
    let targets = parse_targets(&util::read_text(&e.root.join("utils").join("targets.txt")).unwrap_or_default());
    if targets.is_empty() {
        return Err("utils/targets.txt has no sites to test".into());
    }
    let defs: Vec<_> = e
        .strategy_defs()
        .into_iter()
        .filter(|d| d.template.is_some())
        .filter(|d| opts.strategies.is_empty() || opts.strategies.contains(&d.id))
        .collect();
    if defs.is_empty() {
        return Err("No strategies to test".into());
    }
    // Remember what was running so we can put it back.
    let restore = e.tests_begin()?;

    {
        let mut p = e.test.lock().unwrap();
        p.total = defs.len();
    }
    let mut results = Vec::new();
    for (i, d) in defs.iter().enumerate() {
        if e.test_cancel.load(Ordering::SeqCst) {
            break;
        }
        {
            let mut p = e.test.lock().unwrap();
            p.current = i + 1;
            p.current_strategy_id = Some(d.id.clone());
            let snap = p.clone();
            drop(p);
            e.emit("test-progress", &snap);
        }
        e.log(LogLevel::Info, LogSource::App, format!("Testing {} ({}/{})", d.id, i + 1, defs.len()));
        let res = test_one(e, &d.id, &targets);
        let mut c = e.cfg.lock().unwrap();
        c.tests.insert(d.id.clone(), res.clone());
        let _ = crate::settings::save_config(&e.root, &c);
        drop(c);
        results.push(res.clone());
        let mut p = e.test.lock().unwrap();
        p.results.push(res);
        let snap = p.clone();
        drop(p);
        e.emit("test-progress", &snap);
    }

    // Ranking (best first; ties keep menu order)
    let mut ranked: Vec<&StrategyTestResult> = results.iter().filter(|r| r.verdict != Verdict::DidNotStart).collect();
    ranked.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let ranking: Vec<String> = ranked.iter().map(|r| r.strategy_id.clone()).collect();
    if !e.test_cancel.load(Ordering::SeqCst) || !ranking.is_empty() {
        let mut c = e.cfg.lock().unwrap();
        // merge: tested ones first in new order, then previous ranking for untested
        let mut full = ranking.clone();
        for id in &c.last_ranking {
            if !full.contains(id) && !results.iter().any(|r| &r.strategy_id == id) {
                full.push(id.clone());
            }
        }
        c.last_ranking = full;
        let _ = crate::settings::save_config(&e.root, &c);
    }
    e.test.lock().unwrap().ranking = Some(ranking.clone());
    if let Some(best) = ranking.first() {
        e.log(LogLevel::Info, LogSource::App, format!("Best strategy: {best}"));
    }

    e.tests_end(restore);
    Ok(())
}

fn test_one(e: &Arc<Engine>, id: &str, targets: &[Target]) -> StrategyTestResult {
    match e.test_activate(id) {
        Err(err) => {
            e.log(LogLevel::Warn, LogSource::Winws, format!("{id} didn't start: {err}"));
            did_not_start(id)
        }
        Ok(run) => {
            let per = check_targets(targets, 4, &e.test_cancel);
            e.test_deactivate(run);
            summarize(id, &per)
        }
    }
}

fn did_not_start(id: &str) -> StrategyTestResult {
    StrategyTestResult { strategy_id: id.into(), tested_at: util::now_iso(), verdict: Verdict::DidNotStart, score: 0.0, services: vec![] }
}

pub fn cancel(e: &Engine) {
    e.test_cancel.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_file() {
        let t = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../utils/targets.txt")).unwrap();
        let v = parse_targets(&t);
        assert!(v.len() >= 8);
        assert!(v.iter().any(|x| x.group == "Discord" && x.url == "https://discord.com"));
        assert!(v.iter().all(|x| x.url.starts_with("http")));
    }

    /// Needs internet: `cargo test -- --ignored reachable_site`.
    #[test]
    #[ignore]
    fn reachable_site_passes_every_check() {
        let toks = check_url("https://www.gstatic.com", 8);
        assert_eq!(toks, vec![Tok::Ok; 3]);
    }

    #[test]
    fn verdicts() {
        let ok = vec![Tok::Ok, Tok::Ok, Tok::Unsup];
        let bad = vec![Tok::Err, Tok::Err, Tok::Err];
        let r = summarize("a", &[("Discord".into(), ok.clone()), ("YouTube".into(), ok.clone())]);
        assert_eq!(r.verdict, Verdict::Works);
        assert_eq!(r.score, 1.0);
        let r = summarize("b", &[("Discord".into(), ok.clone()), ("YouTube".into(), bad.clone())]);
        assert_eq!(r.verdict, Verdict::Partial);
        assert_eq!(r.services[1].result, ServiceResult::Fail);
        let r = summarize("c", &[("Discord".into(), bad.clone()), ("YouTube".into(), bad)]);
        assert_eq!(r.verdict, Verdict::Fails);
    }
}
