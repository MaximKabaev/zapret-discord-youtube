//! Reads `general*.bat` strategies and turns them into winws2 arguments, the same way
//! `service.bat :service_install` does, so the app stays compatible with upstream files.
use crate::model::{GameFilterMode, StrategyFamily, YoutubeWsMode};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct StrategyDef {
    pub id: String,
    pub file_name: String,
    pub label: String,
    pub family: StrategyFamily,
    pub menu_index: usize,
    pub profiles: Vec<String>,
    /// winws2 arguments with %VARS% still in place (already joined across `^` lines).
    pub template: Option<String>,
    pub parse_error: Option<String>,
}

/// Values substituted into a strategy template.
#[derive(Debug, Clone)]
pub struct ArgContext {
    pub game_filter: String,
    pub game_filter_tcp: String,
    pub game_filter_udp: String,
    pub youtube_ws_options: String,
    pub youtube_ws_profile: String,
    /// Replace `list-exclude.txt` with this file name (in lists/), for presets that un-exclude domains.
    pub exclude_list_override: Option<String>,
    /// Drop `--ipset=` from the "GameFilter UDP" profile so game UDP matches any server IP.
    pub udp_any_ip: bool,
}

impl ArgContext {
    pub fn new(
        mode: GameFilterMode,
        tcp_ports: &str,
        udp_ports: &str,
        udp_any_ip: bool,
        yt: YoutubeWsMode,
        exclude_list_override: Option<String>,
    ) -> Self {
        // Mirrors service.bat :game_switch_status. "12" is the dummy port used when off.
        let (gf, gtcp, gudp) = match mode {
            GameFilterMode::All => (tcp_ports.to_string(), tcp_ports.to_string(), udp_ports.to_string()),
            GameFilterMode::Tcp => (tcp_ports.to_string(), tcp_ports.to_string(), "12".to_string()),
            GameFilterMode::Udp => (udp_ports.to_string(), "12".to_string(), udp_ports.to_string()),
            GameFilterMode::Disabled => ("12".into(), "12".into(), "12".into()),
        };
        let (opts, profile) = youtube_ws_strings(yt);
        Self {
            game_filter: gf,
            game_filter_tcp: gtcp,
            game_filter_udp: gudp,
            youtube_ws_options: opts,
            youtube_ws_profile: profile,
            exclude_list_override,
            udp_any_ip: udp_any_ip && mode.has_udp(),
        }
    }
}

/// Mirrors service.bat :youtube_ws_status / :youtube_ws_mode.
pub fn youtube_ws_strings(mode: YoutubeWsMode) -> (String, String) {
    let (actions, extra) = match mode {
        YoutubeWsMode::Disabled => return (String::new(), String::new()),
        YoutubeWsMode::WsFake => (
            "--lua-desync=fake:blob=gz:tcp_seq=-10000:tcp_ack=-66000:ip_id=zero:repeats=5 --lua-desync=multidisorder:pos=1,midsld:ip_id=zero",
            Some("--blob=gz:0x00000000"),
        ),
        YoutubeWsMode::WsDisorder => ("--lua-desync=multidisorder:pos=1,midsld-1:ip_id=zero", None),
        YoutubeWsMode::WsDisorder2 => ("--lua-desync=multidisorder:pos=1,sld+2,midsld+2,endhost-3:ip_id=zero", None),
    };
    let mut opts = String::from(
        r#"--wf-tcp-empty=1 --ipcache-hostname=1 --lua-init=@"..\lua\wssize-compensate.lua" --lua-init=@"..\lua\wssize-retry.lua""#,
    );
    if let Some(e) = extra {
        opts.push(' ');
        opts.push_str(e);
    }
    let profile = format!(
        "--name=GooglevideoWS --filter-tcp=443 --hostlist-domains=googlevideo.com --payload=all --in-range=-s1 --lua-desync=wssize_first_retry --lua-desync=wssize_compensate --in-range=x --lua-desync=wssize:wsize=1:scale=1 --payload=tls_client_hello {actions} --new"
    );
    (opts, profile)
}

/// Extract the winws2 argument template from a strategy .bat file.
/// Port of the parsing loop in service.bat :service_install.
pub fn parse_bat(text: &str) -> Result<String, String> {
    let mut args = String::new();
    let mut capture = 0u8;
    for raw in text.lines() {
        // `for /f "tokens=*"` strips leading whitespace and skips empty lines.
        let mut line = raw.trim_start().trim_end_matches('\r').to_string();
        if line.is_empty() {
            continue;
        }
        if capture == 0 {
            if line.len() >= 6 && line[..6].eq_ignore_ascii_case("start ") {
                if let Some(pos) = line.find("winws2.exe\"") {
                    line = line[pos + "winws2.exe\"".len()..].to_string();
                    capture = 1;
                } else {
                    continue;
                }
            } else {
                continue;
            }
        }
        if capture == 1 {
            if line.ends_with('^') {
                line.pop();
            } else {
                capture = 2;
            }
            let piece = line.trim();
            if !piece.is_empty() {
                if !args.is_empty() {
                    args.push(' ');
                }
                args.push_str(piece);
            }
            if capture == 2 {
                break;
            }
        }
    }
    match capture {
        0 => Err("no `start ... winws2.exe` line found".into()),
        1 => Err("command never ends (last line has a trailing ^)".into()),
        _ => Ok(args),
    }
}

/// Split on whitespace outside double quotes. Quotes stay in the tokens.
pub fn tokenize(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    for c in s.chars() {
        match c {
            '"' => {
                in_q = !in_q;
                cur.push(c);
            }
            c if c.is_whitespace() && !in_q => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Profile names (--name=...) in order.
pub fn profile_names(template: &str) -> Vec<String> {
    tokenize(template)
        .into_iter()
        .filter_map(|t| t.strip_prefix("--name=").map(|v| v.trim_matches('"').to_string()))
        .collect()
}

/// Build the final winws2 argument string (starting with --chdir) as service.bat would put
/// into the service binPath, plus the app's transforms.
pub fn build_args(template: &str, ctx: &ArgContext) -> String {
    let substituted = template
        .replace("%BIN%", r".\")
        .replace("%LISTS%", r"..\lists\")
        .replace("%LUA%", r"..\lua\")
        .replace("%GameFilterTCP%", &ctx.game_filter_tcp)
        .replace("%GameFilterUDP%", &ctx.game_filter_udp)
        .replace("%GameFilter%", &ctx.game_filter)
        .replace("%YoutubeWSOptions%", &ctx.youtube_ws_options)
        .replace("%YoutubeWSProfile%", &ctx.youtube_ws_profile);

    let mut tokens = tokenize(&substituted);

    if let Some(name) = &ctx.exclude_list_override {
        let from = r"..\lists\list-exclude.txt";
        let to = format!(r"..\lists\{name}");
        for t in tokens.iter_mut() {
            if t.contains(from) {
                *t = t.replace(from, &to);
            }
        }
    }

    if ctx.udp_any_ip {
        // Within the profile named "GameFilter UDP" (up to the next --new), drop --ipset=.
        let mut in_profile = false;
        tokens.retain(|t| {
            if t == "--new" {
                in_profile = false;
                return true;
            }
            if let Some(v) = t.strip_prefix("--name=") {
                in_profile = v.trim_matches('"').eq_ignore_ascii_case("GameFilter UDP");
                return true;
            }
            !(in_profile && t.starts_with("--ipset="))
        });
    }

    let mut out = String::from("--chdir");
    for t in tokens {
        out.push(' ');
        out.push_str(&t);
    }
    out
}

/// Human label for a strategy id like "general (FAKE TLS AUTO ALT2)".
pub fn label_for(id: &str) -> String {
    let inner = match (id.find('('), id.rfind(')')) {
        (Some(a), Some(b)) if b > a => &id[a + 1..b],
        _ => return "General".into(),
    };
    let mut words = Vec::new();
    for w in inner.split_whitespace() {
        // Split trailing digits: ALT11 -> ALT 11
        let digits_at = w.find(|c: char| c.is_ascii_digit()).unwrap_or(w.len());
        let (head, num) = w.split_at(digits_at);
        let head = match head.to_ascii_uppercase().as_str() {
            "ALT" => "ALT".to_string(),
            "TLS" => "TLS".to_string(),
            "EXP" => "Experimental".to_string(),
            other => {
                let mut c = other.chars();
                match c.next() {
                    Some(f) => f.to_string() + &c.as_str().to_ascii_lowercase(),
                    None => String::new(),
                }
            }
        };
        if !head.is_empty() {
            words.push(head);
        }
        if !num.is_empty() {
            words.push(num.to_string());
        }
    }
    words.join(" ")
}

pub fn family_for(id: &str) -> StrategyFamily {
    let u = id.to_ascii_uppercase();
    if u.contains("FAKE TLS") {
        StrategyFamily::FakeTls
    } else if u.contains("SIMPLE FAKE") {
        StrategyFamily::SimpleFake
    } else if u.contains("(EXP") {
        StrategyFamily::Experimental
    } else if u.contains("(ALT") {
        StrategyFamily::Alt
    } else {
        StrategyFamily::General
    }
}

/// Sort key used by service.bat: digit runs left-padded to 8.
pub fn natural_key(name: &str) -> String {
    let mut out = String::new();
    let mut num = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_digit() {
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push_str(&format!("{:0>8}", num));
                num.clear();
            }
            out.push(c);
        }
    }
    if !num.is_empty() {
        out.push_str(&format!("{:0>8}", num));
    }
    out
}

/// All strategy .bat files in root (everything *.bat not starting with "service"), in service.bat menu order.
pub fn discover(root: &Path) -> Vec<StrategyDef> {
    let mut files: Vec<String> = std::fs::read_dir(root)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| {
                    let l = n.to_lowercase();
                    l.ends_with(".bat") && !l.starts_with("service")
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort_by_key(|n| natural_key(n));

    files
        .into_iter()
        .enumerate()
        .map(|(i, file_name)| {
            let id = file_name[..file_name.len() - 4].to_string();
            let (template, parse_error) = match std::fs::read(root.join(&file_name)) {
                Ok(bytes) => match parse_bat(&String::from_utf8_lossy(&bytes)) {
                    Ok(t) => (Some(t), None),
                    Err(e) => (None, Some(e)),
                },
                Err(e) => (None, Some(e.to_string())),
            };
            let mut profiles = template.as_deref().map(profile_names).unwrap_or_default();
            profiles.retain(|p| !p.is_empty());
            StrategyDef {
                label: label_for(&id),
                family: family_for(&id),
                menu_index: i + 1,
                profiles,
                template,
                parse_error,
                file_name,
                id,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn labels() {
        assert_eq!(label_for("general"), "General");
        assert_eq!(label_for("general (ALT11)"), "ALT 11");
        assert_eq!(label_for("general (ALT)"), "ALT");
        assert_eq!(label_for("general (FAKE TLS AUTO ALT2)"), "Fake TLS Auto ALT 2");
        assert_eq!(label_for("general (SIMPLE FAKE)"), "Simple Fake");
        assert_eq!(label_for("general (EXP)"), "Experimental");
    }

    #[test]
    fn all_repo_strategies_parse() {
        let defs = discover(&repo_root());
        assert!(defs.len() >= 20, "found {}", defs.len());
        for d in &defs {
            assert!(d.parse_error.is_none(), "{}: {:?}", d.id, d.parse_error);
            let t = d.template.as_ref().unwrap();
            assert!(t.starts_with("--wf-tcp-out="), "{}: {}", d.id, &t[..40.min(t.len())]);
            assert!(d.profiles.iter().any(|p| p == "GameFilter UDP"), "{}", d.id);
            assert!(!t.contains('^'), "{}", d.id);
        }
    }

    #[test]
    fn menu_order_matches_service_bat() {
        let defs = discover(&repo_root());
        let ids: Vec<_> = defs.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids[0], "general (ALT)");
        assert_eq!(ids[1], "general (ALT2)");
        assert_eq!(ids[10], "general (ALT11)"); // the owner's "number 11"
    }

    #[test]
    fn build_args_like_service_bat() {
        let defs = discover(&repo_root());
        let d = defs.iter().find(|d| d.id == "general").unwrap();
        let ctx = ArgContext::new(GameFilterMode::Disabled, "1024-65535", "1024-65535", false, YoutubeWsMode::Disabled, None);
        let a = build_args(d.template.as_ref().unwrap(), &ctx);
        assert!(a.starts_with("--chdir --wf-tcp-out=80,443,2053,2083,2087,2096,8443,12 --wf-udp-out=443,19294-19344,50000-50100,12"), "{a}");
        assert!(a.contains(r#"--lua-init=@"..\lua\blobs.lua""#), "{a}");
        assert!(a.contains(r#"--hostlist="..\lists\list-general.txt""#), "{a}");
        assert!(!a.contains('%'), "{a}");
        assert!(!a.contains("  "), "{a}");
    }

    #[test]
    fn game_filter_and_transforms() {
        let defs = discover(&repo_root());
        let d = defs.iter().find(|d| d.id == "general (ALT11)").unwrap();
        let ctx = ArgContext::new(
            GameFilterMode::All,
            "1024-65535",
            "1024-65535",
            true,
            YoutubeWsMode::WsDisorder,
            Some("list-exclude-app.txt".into()),
        );
        let a = build_args(d.template.as_ref().unwrap(), &ctx);
        assert!(a.contains("--wf-udp-out=443,19294-19344,50000-50100,1024-65535"), "{a}");
        assert!(a.contains("--name=GooglevideoWS"), "{a}");
        assert!(a.contains(r#"..\lists\list-exclude-app.txt"#), "{a}");
        assert!(!a.contains(r#"..\lists\list-exclude.txt""#), "{a}");
        // GameFilter UDP profile lost its --ipset=, GameFilter TCP kept it
        let udp = a.split("--name=\"GameFilter UDP\"").nth(1).unwrap();
        assert!(!udp.contains("--ipset="), "{udp}");
        let tcp = a.split("--name=\"GameFilter TCP\"").nth(1).unwrap().split("--new").next().unwrap();
        assert!(tcp.contains("--ipset="), "{tcp}");
    }
}
