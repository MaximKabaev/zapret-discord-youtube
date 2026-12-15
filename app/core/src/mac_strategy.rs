//! Strategies of the macOS engine (naladwepo/zapret-for-mac): TOML files converted from the same
//! Flowseal `.bat` files. Pure text handling, compiled on every platform so it is unit-tested in CI.
//!
//! The app never edits the shipped files. It writes one derived strategy, `zapret-app.toml`, with the
//! user's settings applied (Game Filter ports, Game UDP to any server, the exclude-list override),
//! which is the macOS equivalent of the winws2 arguments built in `strategy::build_args`.
use crate::model::{GameFilterMode, StrategyFamily};
use crate::strategy::{family_for, label_for, natural_key, StrategyDef};
use std::path::Path;

/// Name of the derived strategy the app activates in the daemon.
pub const APP_STRATEGY: &str = "zapret-app";
/// Port the converter uses for "Game Filter off" (same dummy port as service.bat).
const GAME_PLACEHOLDER: &str = "12";
pub const CLOUD_GAMING_ID: &str = "cloud-gaming";

/// Settings applied to a strategy.
#[derive(Debug, Clone)]
pub struct TomlContext {
    pub game_filter: GameFilterMode,
    pub tcp_ports: String,
    pub udp_ports: String,
    pub udp_any_ip: bool,
    /// Replacement for list-exclude.txt (presets that need Epic domains etc. un-excluded).
    pub exclude_override: Option<String>,
}

fn top_level_string(text: &str, key: &str) -> Option<String> {
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            break;
        }
        if let Some(rest) = t.strip_prefix(key) {
            let rest = rest.trim_start();
            if let Some(v) = rest.strip_prefix('=') {
                return Some(v.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

/// Strategy id shared with Windows: the source .bat name without extension ("general (ALT11)"),
/// so test results, recommendations and the saved strategy mean the same thing on both platforms.
pub fn strategy_id(text: &str, file_stem: &str) -> String {
    if file_stem == CLOUD_GAMING_ID {
        return CLOUD_GAMING_ID.into();
    }
    match top_level_string(text, "source") {
        Some(src) if src.to_ascii_lowercase().ends_with(".bat") => src[..src.len() - 4].to_string(),
        _ => file_stem.to_string(),
    }
}

pub fn profile_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_profile = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            in_profile = t == "[[profile]]";
            continue;
        }
        if in_profile {
            if let Some(v) = t.strip_prefix("name").map(str::trim_start).and_then(|r| r.strip_prefix('=')) {
                out.push(v.trim().trim_matches('"').to_string());
                in_profile = false;
            }
        }
    }
    out
}

/// All strategies in a directory, in the same order as the Windows menu.
pub fn discover(dir: &Path) -> Vec<StrategyDef> {
    let mut defs: Vec<StrategyDef> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.to_ascii_lowercase().ends_with(".toml") && !n.starts_with(APP_STRATEGY))
                .filter_map(|file_name| {
                    let stem = file_name[..file_name.len() - 5].to_string();
                    let (template, parse_error) = match std::fs::read_to_string(dir.join(&file_name)) {
                        Ok(t) if t.contains("[[profile]]") => (Some(t), None),
                        Ok(_) => (None, Some("no profiles in this file".to_string())),
                        Err(e) => (None, Some(e.to_string())),
                    };
                    let id = template.as_deref().map(|t| strategy_id(t, &stem)).unwrap_or_else(|| stem.clone());
                    let (label, family) = if id == CLOUD_GAMING_ID {
                        ("Cloud gaming".to_string(), StrategyFamily::General)
                    } else {
                        (label_for(&id), family_for(&id))
                    };
                    Some(StrategyDef {
                        profiles: template.as_deref().map(profile_names).unwrap_or_default(),
                        id,
                        file_name,
                        label,
                        family,
                        menu_index: 0,
                        template,
                        parse_error,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    // Windows menu order (natural sort of "<id>.bat"); cloud-gaming last.
    defs.sort_by_key(|d| (d.id == CLOUD_GAMING_ID, natural_key(&format!("{}.bat", d.id))));
    for (i, d) in defs.iter_mut().enumerate() {
        d.menu_index = i + 1;
    }
    defs
}

fn port_items(ports: &str) -> Vec<String> {
    ports.split(',').map(str::trim).filter(|p| !p.is_empty()).map(|p| format!("\"{p}\"")).collect()
}

/// Replace the "12" placeholder in a TOML string array line with real ports.
fn replace_placeholder(line: &str, ports: &str) -> String {
    let needle = format!("\"{GAME_PLACEHOLDER}\"");
    if !line.contains(&needle) {
        return line.to_string();
    }
    line.replace(&needle, &port_items(ports).join(", "))
}

fn ports_line_has_placeholder(t: &str) -> bool {
    t.starts_with("ports") && t.contains(&format!("\"{GAME_PLACEHOLDER}\""))
}

/// Build the derived strategy text from a shipped one.
pub fn build_toml(template: &str, ctx: &TomlContext) -> String {
    let tcp_on = ctx.game_filter.has_tcp();
    let udp_on = ctx.game_filter.has_udp();
    let mut out: Vec<String> = Vec::new();
    // Profiles are rewritten as whole blocks: the ipset line may come after the ports line.
    let mut block: Vec<String> = Vec::new();
    let mut in_block = false;
    let mut section = String::new();
    let mut named = false;

    let flush = |block: &mut Vec<String>, out: &mut Vec<String>| {
        if block.is_empty() {
            return;
        }
        let proto_udp = block.iter().any(|l| l.trim().replace(' ', "") == "proto=\"udp\"");
        let game = block.iter().any(|l| ports_line_has_placeholder(l.trim()));
        for l in block.drain(..) {
            let t = l.trim();
            if game && ports_line_has_placeholder(t) {
                let on = if proto_udp { udp_on } else { tcp_on };
                let ports = if proto_udp { &ctx.udp_ports } else { &ctx.tcp_ports };
                out.push(if on { replace_placeholder(&l, ports) } else { l.clone() });
                continue;
            }
            if game && proto_udp && udp_on && ctx.udp_any_ip && (t.starts_with("ipset ") || t.starts_with("ipset=")) {
                out.push(format!("# zapret-app: Game UDP to any server, was: {t}"));
                continue;
            }
            out.push(l);
        }
    };

    for line in template.lines() {
        let t = line.trim();
        let mut l = line.to_string();
        if t.starts_with('[') {
            section = t.to_string();
            if t == "[[profile]]" {
                flush(&mut block, &mut out);
                in_block = true;
            }
        }
        if !named && section.is_empty() && t.starts_with("name") && t.contains('=') {
            l = format!("name = \"{APP_STRATEGY}\"");
            named = true;
        }
        if section == "[window]" {
            if t.starts_with("tcp") && tcp_on {
                l = replace_placeholder(&l, &ctx.tcp_ports);
            } else if t.starts_with("udp") && udp_on {
                l = replace_placeholder(&l, &ctx.udp_ports);
            }
        }
        if let Some(name) = &ctx.exclude_override {
            l = l.replace("\"list-exclude.txt\"", &format!("\"{name}\""));
        }
        if in_block {
            block.push(l);
        } else {
            out.push(l);
        }
    }
    flush(&mut block, &mut out);
    let mut s = out.join("\n");
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"# Generated by batconv from "general (ALT11).bat"
name = "general-alt11"
description = "x"
source = "general (ALT11).bat"

[window]
tcp = ["80", "443", "12"]
udp = ["443", "12"]

[[profile]]
name = "p1-udp-443"

[profile.filter]
proto = "udp"
ports = ["443"]
hostlist_exclude = ["list-exclude.txt", "list-exclude-user.txt"]

[[profile]]
name = "p7-tcp-12"

[profile.filter]
proto = "tcp"
ports = ["12"]
ipset = ["ipset-all.txt"]

[[profile]]
name = "p8-udp-12"

[profile.filter]
proto = "udp"
ports = ["12"]
ipset = ["ipset-all.txt"]
ipset_exclude = ["ipset-exclude.txt"]

[[profile.ops]]
op = "fake"
"#;

    fn ctx(mode: GameFilterMode, any: bool) -> TomlContext {
        TomlContext {
            game_filter: mode,
            tcp_ports: "1024-65535".into(),
            udp_ports: "1024-1934,1936-65535".into(),
            udp_any_ip: any,
            exclude_override: None,
        }
    }

    #[test]
    fn ids_and_profiles() {
        assert_eq!(strategy_id(SAMPLE, "general-alt11"), "general (ALT11)");
        assert_eq!(strategy_id("name = \"cloud-gaming\"\nsource = \"general (ALT3).bat\"", "cloud-gaming"), "cloud-gaming");
        assert_eq!(profile_names(SAMPLE), vec!["p1-udp-443", "p7-tcp-12", "p8-udp-12"]);
    }

    #[test]
    fn game_filter_off_keeps_placeholders() {
        let out = build_toml(SAMPLE, &ctx(GameFilterMode::Disabled, true));
        assert!(out.contains("name = \"zapret-app\""));
        assert!(out.contains("tcp = [\"80\", \"443\", \"12\"]"));
        assert!(out.contains("ipset = [\"ipset-all.txt\"]"));
        assert!(!out.contains("general-alt11\""));
    }

    #[test]
    fn game_filter_all_and_any_ip() {
        let out = build_toml(SAMPLE, &ctx(GameFilterMode::All, true));
        assert!(out.contains("tcp = [\"80\", \"443\", \"1024-65535\"]"), "{out}");
        assert!(out.contains("udp = [\"443\", \"1024-1934\", \"1936-65535\"]"), "{out}");
        // tcp game profile keeps its ipset, udp game profile loses it
        let tcp_block = out.split("p7-tcp-12").nth(1).unwrap().split("[[profile]]").next().unwrap();
        assert!(tcp_block.contains("ipset = [\"ipset-all.txt\"]"));
        assert!(tcp_block.contains("ports = [\"1024-65535\"]"));
        let udp_block = out.split("p8-udp-12").nth(1).unwrap();
        assert!(udp_block.contains("# zapret-app: Game UDP to any server, was: ipset = [\"ipset-all.txt\"]"));
        assert!(udp_block.contains("ipset_exclude = [\"ipset-exclude.txt\"]"));
        assert!(udp_block.contains("ports = [\"1024-1934\", \"1936-65535\"]"));
    }

    #[test]
    fn tcp_only_and_exclude_override() {
        let mut c = ctx(GameFilterMode::Tcp, false);
        c.exclude_override = Some("list-exclude-app.txt".into());
        let out = build_toml(SAMPLE, &c);
        assert!(out.contains("udp = [\"443\", \"12\"]"));
        assert!(out.contains("tcp = [\"80\", \"443\", \"1024-65535\"]"));
        assert!(out.contains("\"list-exclude-app.txt\", \"list-exclude-user.txt\""));
        assert!(!out.contains("\"list-exclude.txt\""));
    }

    #[test]
    fn upstream_strategies_parse() {
        // Shipped with the macOS engine; present after scripts/fetch-mac-engine.sh ran.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../mac-engine/strategies"));
        if !dir.exists() {
            return;
        }
        let defs = discover(dir);
        assert!(defs.len() >= 20);
        assert!(defs.iter().any(|d| d.id == "general (ALT11)" && d.label == "ALT 11"));
        assert_eq!(defs.last().unwrap().id, CLOUD_GAMING_ID);
        for d in &defs {
            let t = d.template.as_ref().unwrap();
            let out = build_toml(t, &ctx(GameFilterMode::All, true));
            assert!(out.contains("name = \"zapret-app\""), "{}", d.id);
            assert_eq!(out.matches("[[profile]]").count(), t.matches("[[profile]]").count(), "{}", d.id);
        }
    }
}
