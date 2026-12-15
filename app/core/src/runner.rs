//! Native port of `utils/test zapret.ps1` (standard mode): run each strategy, curl the
//! targets from utils/targets.txt, and turn results into verdicts + a ranking.
use crate::model::*;
use crate::{sys, util, Engine};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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

fn curl_check(url: &str, extra: &[&str], timeout: u32) -> Tok {
    let t = timeout.to_string();
    let ct = timeout.min(2).to_string();
    let mut args: Vec<&str> = vec!["-q", "--noproxy", "*", "-I", "-s", "-m", &t, "--connect-timeout", &ct, "-o", "NUL", "-w", "%{http_code}", "--show-error"];
    args.extend_from_slice(extra);
    args.push(url);
    let Ok(o) = sys::run_hidden("curl.exe", &args) else { return Tok::Err };
    let err = util::decode(&o.stderr).to_ascii_lowercase();
    if ["could not resolve host", "certificate", "self signed", "self-signed", "unable to get local issuer"].iter().any(|s| err.contains(s)) {
        return Tok::Err;
    }
    let code = o.status.code().unwrap_or(-1);
    if code == 35 || ["does not support", "not supported", "unsupported", "unrecognized option", "unknown option"].iter().any(|s| err.contains(s)) {
        return Tok::Unsup;
    }
    if o.status.success() {
        Tok::Ok
    } else {
        Tok::Err
    }
}

const TESTS: [&[&str]; 3] = [&["--http1.1"], &["--tlsv1.2", "--tls-max", "1.2"], &["--tlsv1.3", "--tls-max", "1.3"]];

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
                let toks: Vec<Tok> = TESTS.iter().map(|x| curl_check(&t.url, x, timeout)).collect();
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
    let service_was_running = sys::service_state(sys::SERVICE_NAME) == ServiceState::Running;
    let manual_prev = e.manual.lock().unwrap().as_ref().map(|m| m.strategy.clone());
    if let Some(mut m) = e.manual.lock().unwrap().take() {
        let _ = m.child.kill();
        let _ = m.child.wait();
    }
    if service_was_running {
        e.log(LogLevel::Info, LogSource::App, "Pausing the zapret service while testing");
        sys::stop_service(sys::SERVICE_NAME, 10000)?;
    }
    sys::kill_winws();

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
    sys::kill_winws();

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

    // Restore
    if service_was_running {
        if let Err(err) = sys::start_service(sys::SERVICE_NAME) {
            e.log(LogLevel::Warn, LogSource::Service, format!("Couldn't resume the service: {err}"));
        }
    } else if let Some(s) = manual_prev {
        let _ = e.start_manual(&s);
    }
    Ok(())
}

fn test_one(e: &Arc<Engine>, id: &str, targets: &[Target]) -> StrategyTestResult {
    sys::kill_winws();
    let args = match e.effective_args(id, true) {
        Ok(a) => a,
        Err(err) => {
            e.log(LogLevel::Warn, LogSource::App, err);
            return did_not_start(id);
        }
    };
    let mut child = match sys::spawn_winws(&e.bin_dir(), &args) {
        Ok(c) => c,
        Err(err) => {
            e.log(LogLevel::Warn, LogSource::Winws, format!("{id}: {err}"));
            return did_not_start(id);
        }
    };
    std::thread::sleep(Duration::from_millis(1500));
    if let Ok(Some(_)) = child.try_wait() {
        let mut s = String::new();
        if let Some(mut out) = child.stderr.take() {
            use std::io::Read;
            let _ = out.read_to_string(&mut s);
        }
        e.log(LogLevel::Warn, LogSource::Winws, format!("{id} didn't start: {}", s.trim()));
        return did_not_start(id);
    }
    let per = check_targets(targets, 4, &e.test_cancel);
    let _ = child.kill();
    let _ = child.wait();
    sys::kill_winws();
    std::thread::sleep(Duration::from_millis(300));
    summarize(id, &per)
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
