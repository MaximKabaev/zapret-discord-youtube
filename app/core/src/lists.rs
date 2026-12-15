//! Domain / IP lists. The app never edits upstream lists; it writes:
//! - user lists (`*-user.txt`, gitignored upstream) — custom domains/exclusions;
//! - a managed block in `list-general-user.txt` (preset domains);
//! - a managed block in `ipset-all.txt` (preset + custom IPs), re-applied after mode switches/updates;
//! - `list-exclude-app.txt`: list-exclude.txt minus domains that enabled presets un-exclude.
use crate::model::{EntryKind, ParsedEntry};
use crate::settings::IPSET_PLACEHOLDER;
use crate::util::{data_lines, read_text, write_text};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

pub const BLOCK_START: &str = "# >>> zapret-app: managed block, edit in the app <<<";
pub const BLOCK_END: &str = "# >>> end zapret-app <<<";
pub const DOMAIN_PLACEHOLDER: &str = "domain.example.abc";
pub const EXCLUDE_APP_FILE: &str = "list-exclude-app.txt";

pub fn lists_dir(root: &Path) -> PathBuf {
    root.join("lists")
}
pub fn general_user(root: &Path) -> PathBuf {
    lists_dir(root).join("list-general-user.txt")
}
pub fn exclude_user(root: &Path) -> PathBuf {
    lists_dir(root).join("list-exclude-user.txt")
}
pub fn ipset_exclude_user(root: &Path) -> PathBuf {
    lists_dir(root).join("ipset-exclude-user.txt")
}

/// Port of service.bat :load_user_lists — create user lists with upstream defaults.
pub fn ensure_user_lists(root: &Path) -> std::io::Result<()> {
    let d = lists_dir(root);
    std::fs::create_dir_all(&d)?;
    if !ipset_exclude_user(root).exists() {
        write_text(&ipset_exclude_user(root), &format!("{IPSET_PLACEHOLDER}\r\n"))?;
    }
    if !general_user(root).exists() {
        write_text(&general_user(root), &format!("# Never leave this file empty\r\n{DOMAIN_PLACEHOLDER}\r\n"))?;
    }
    if !exclude_user(root).exists() {
        write_text(&exclude_user(root), &format!("{DOMAIN_PLACEHOLDER}\r\n"))?;
    }
    Ok(())
}

/// Split file text into (lines outside the managed block, lines inside it).
pub fn split_block(text: &str) -> (Vec<String>, Vec<String>) {
    let mut outside = Vec::new();
    let mut inside = Vec::new();
    let mut in_block = false;
    for l in text.lines() {
        let t = l.trim_end_matches('\r');
        if t.trim() == BLOCK_START {
            in_block = true;
            continue;
        }
        if t.trim() == BLOCK_END {
            in_block = false;
            continue;
        }
        if in_block {
            if !t.trim().is_empty() && !t.trim().starts_with('#') {
                inside.push(t.trim().to_string());
            }
        } else {
            outside.push(t.to_string());
        }
    }
    (outside, inside)
}

/// Rewrite the managed block of a file (created if missing). Empty `lines` removes the block.
pub fn set_block(path: &Path, lines: &[String]) -> std::io::Result<()> {
    let text = read_text(path).unwrap_or_default();
    let (mut outside, _) = split_block(&text);
    while outside.last().is_some_and(|l| l.trim().is_empty()) {
        outside.pop();
    }
    let mut out = outside.join("\r\n");
    if !lines.is_empty() {
        if !out.is_empty() {
            out.push_str("\r\n");
        }
        out.push_str(BLOCK_START);
        out.push_str("\r\n");
        for l in lines {
            out.push_str(l);
            out.push_str("\r\n");
        }
        out.push_str(BLOCK_END);
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str("\r\n");
    }
    write_text(path, &out)
}

/// User-visible entries of a list file (outside the managed block, minus placeholders/comments).
pub fn user_entries(path: &Path) -> Vec<String> {
    let text = read_text(path).unwrap_or_default();
    let (outside, _) = split_block(&text);
    outside
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with(';'))
        .filter(|l| *l != DOMAIN_PLACEHOLDER && *l != IPSET_PLACEHOLDER)
        .map(str::to_string)
        .collect()
}

/// Add entries outside the managed block (dedup, case-insensitive).
pub fn add_user_entries(path: &Path, values: &[String]) -> std::io::Result<()> {
    let text = read_text(path).unwrap_or_default();
    let (mut outside, inside) = split_block(&text);
    let existing: Vec<String> = outside.iter().map(|l| l.trim().to_ascii_lowercase()).collect();
    while outside.last().is_some_and(|l| l.trim().is_empty()) {
        outside.pop();
    }
    for v in values {
        if !existing.contains(&v.to_ascii_lowercase()) && !outside.iter().any(|l| l.trim().eq_ignore_ascii_case(v)) {
            outside.push(v.clone());
        }
    }
    rewrite(path, outside, inside)
}

pub fn remove_user_entry(path: &Path, value: &str) -> std::io::Result<()> {
    let text = read_text(path).unwrap_or_default();
    let (mut outside, inside) = split_block(&text);
    outside.retain(|l| !l.trim().eq_ignore_ascii_case(value));
    // never leave a hostlist empty (upstream warns about it): keep the placeholder
    if !outside.iter().any(|l| {
        let t = l.trim();
        !t.is_empty() && !t.starts_with('#')
    }) && inside.is_empty()
    {
        let ph = if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ipset")) {
            IPSET_PLACEHOLDER
        } else {
            DOMAIN_PLACEHOLDER
        };
        outside.push(ph.to_string());
    }
    rewrite(path, outside, inside)
}

fn rewrite(path: &Path, outside: Vec<String>, inside: Vec<String>) -> std::io::Result<()> {
    let mut out = outside.join("\r\n");
    out.push_str("\r\n");
    write_text(path, &out)?;
    if inside.is_empty() {
        Ok(())
    } else {
        set_block(path, &inside)
    }
}

/// Write lists/list-exclude-app.txt = list-exclude.txt without `unexclude` domains (and their subdomains).
/// Returns Some(file name) if an override is needed, None otherwise.
pub fn write_effective_exclude(root: &Path, unexclude: &[String]) -> std::io::Result<Option<String>> {
    let target = lists_dir(root).join(EXCLUDE_APP_FILE);
    if unexclude.is_empty() {
        if target.exists() {
            let _ = std::fs::remove_file(&target);
        }
        return Ok(None);
    }
    let src = read_text(&lists_dir(root).join("list-exclude.txt")).unwrap_or_default();
    let un: Vec<String> = unexclude.iter().map(|d| d.to_ascii_lowercase()).collect();
    let kept: Vec<&str> = src
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| {
            let t = l.trim().to_ascii_lowercase();
            !un.iter().any(|u| t == *u || t.ends_with(&format!(".{u}")))
        })
        .collect();
    let mut out = String::from("# Generated by the Zapret app from list-exclude.txt. Do not edit.\r\n");
    out.push_str(&kept.join("\r\n"));
    out.push_str("\r\n");
    write_text(&target, &out)?;
    Ok(Some(EXCLUDE_APP_FILE.to_string()))
}

// ---------------- parsing user input ----------------

pub fn is_valid_domain(d: &str) -> bool {
    if d.len() > 253 || !d.contains('.') {
        return false;
    }
    d.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    }) && !d.rsplit('.').next().unwrap_or("").chars().all(|c| c.is_ascii_digit())
}

/// Normalize "1.2.3.4", "1.2.3.0/24", "2001:db8::/32". Returns canonical text.
pub fn parse_ip_or_cidr(s: &str) -> Option<String> {
    let (addr, prefix) = match s.split_once('/') {
        Some((a, p)) => (a, Some(p)),
        None => (s, None),
    };
    let ip: IpAddr = addr.parse().ok()?;
    let max = if ip.is_ipv4() { 32 } else { 128 };
    match prefix {
        None => Some(ip.to_string()),
        Some(p) => {
            let p: u8 = p.parse().ok()?;
            (p <= max).then(|| format!("{ip}/{p}"))
        }
    }
}

/// Turn free text ("https://www.foo.com/path", "*.bar.org", "1.2.3.0/24") into an entry.
pub fn parse_entry(input: &str) -> ParsedEntry {
    let raw = input.trim();
    let mut e = ParsedEntry { input: input.to_string(), value: None, kind: None, error: None, already_covered: false };
    if raw.is_empty() {
        e.error = Some("empty".into());
        return e;
    }
    if let Some(ip) = parse_ip_or_cidr(raw) {
        e.value = Some(ip);
        e.kind = Some(EntryKind::Ip);
        return e;
    }
    if let Some((a, p)) = raw.split_once('/') {
        if a.parse::<IpAddr>().is_ok() && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) {
            e.error = Some("invalid subnet (prefix too long)".into());
            return e;
        }
    }
    let mut s = raw.to_ascii_lowercase();
    if let Some(i) = s.find("://") {
        s = s[i + 3..].to_string();
    }
    if let Some(i) = s.find(['/', '?', '#']) {
        s.truncate(i);
    }
    if let Some(i) = s.rfind('@') {
        s = s[i + 1..].to_string();
    }
    // host:port (but not IPv6)
    if s.matches(':').count() == 1 {
        s = s.split(':').next().unwrap_or("").to_string();
    }
    let s = s.trim_start_matches("*.").trim_start_matches('.').trim_end_matches('.');
    if let Some(ip) = parse_ip_or_cidr(s) {
        e.value = Some(ip);
        e.kind = Some(EntryKind::Ip);
        return e;
    }
    let s = s.strip_prefix("www.").filter(|r| r.contains('.')).unwrap_or(s);
    if is_valid_domain(s) {
        e.value = Some(s.to_string());
        e.kind = Some(EntryKind::Domain);
    } else {
        e.error = Some("not a domain, link or IP address".into());
    }
    e
}

/// Parse a pasted blob: split on whitespace, commas and semicolons; dedupe by value.
pub fn parse_entries(text: &str) -> Vec<ParsedEntry> {
    let mut seen = std::collections::HashSet::new();
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter(|t| !t.trim().is_empty())
        .map(parse_entry)
        .filter(|e| match &e.value {
            Some(v) => seen.insert(v.clone()),
            None => true,
        })
        .collect()
}

/// True if `domain` equals or is a subdomain of any entry (zapret hostlist semantics).
pub fn domain_covered<'a>(domain: &str, list: impl IntoIterator<Item = &'a str>) -> bool {
    let d = domain.to_ascii_lowercase();
    list.into_iter().any(|e| {
        let e = e.trim().trim_start_matches('^').to_ascii_lowercase();
        !e.is_empty() && (d == e || d.ends_with(&format!(".{e}")))
    })
}

fn v4_range(cidr: &str) -> Option<(u32, u32)> {
    let (a, p) = cidr.split_once('/').unwrap_or((cidr, "32"));
    let ip: Ipv4Addr = a.parse().ok()?;
    let p: u32 = p.parse().ok()?;
    if p > 32 {
        return None;
    }
    let mask = if p == 0 { 0 } else { u32::MAX << (32 - p) };
    let start = u32::from(ip) & mask;
    Some((start, start | !mask))
}

/// True if an IPv4 address/CIDR is inside any of the given ranges (IPv6: exact match only).
pub fn ip_covered<'a>(value: &str, list: impl IntoIterator<Item = &'a str>) -> bool {
    match v4_range(value) {
        Some((s, e)) => list.into_iter().any(|r| v4_range(r.trim()).is_some_and(|(rs, re)| rs <= s && e <= re)),
        None => list.into_iter().any(|r| r.trim().eq_ignore_ascii_case(value)),
    }
}

/// Domains covered by upstream lists the strategies always use.
pub fn builtin_domains(root: &Path) -> Vec<String> {
    let mut v = Vec::new();
    for f in ["list-general.txt", "list-google.txt"] {
        if let Some(t) = read_text(&lists_dir(root).join(f)) {
            v.extend(data_lines(&t).map(str::to_string));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_inputs() {
        let p = |s: &str| parse_entry(s).value;
        assert_eq!(p("https://www.GitHub.com/foo?x=1").as_deref(), Some("github.com"));
        assert_eq!(p("*.tailscale.com").as_deref(), Some("tailscale.com"));
        assert_eq!(p("api.example.org:8443").as_deref(), Some("api.example.org"));
        assert_eq!(p("1.2.3.4").as_deref(), Some("1.2.3.4"));
        assert_eq!(p("1.2.3.0/24").as_deref(), Some("1.2.3.0/24"));
        assert_eq!(p("2001:db8::/32").as_deref(), Some("2001:db8::/32"));
        assert_eq!(p("http://10.0.0.1:8080/x").as_deref(), Some("10.0.0.1"));
        assert_eq!(p("www.com").as_deref(), Some("www.com"));
        assert!(p("hello").is_none());
        assert!(p("1.2.3.0/33").is_none());
        assert!(p("foo..com").is_none());
        let many = parse_entries("github.com, https://github.com\n1.1.1.1;bad");
        assert_eq!(many.len(), 3);
    }

    #[test]
    fn coverage() {
        assert!(domain_covered("cdn.discordapp.com", ["discordapp.com"]));
        assert!(!domain_covered("notdiscordapp.com", ["discordapp.com"]));
        assert!(domain_covered("dns.google", ["^dns.google"]));
        assert!(ip_covered("104.16.1.1", ["104.16.0.0/13"]));
        assert!(ip_covered("104.16.0.0/16", ["104.16.0.0/13"]));
        assert!(!ip_covered("8.8.8.8", ["104.16.0.0/13"]));
    }

    #[test]
    fn managed_block_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("ipset-all.txt");
        std::fs::write(&p, "203.0.113.113/32\r\n").unwrap();
        set_block(&p, &["1.1.1.0/24".into(), "2.2.2.2".into()]).unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(t.starts_with("203.0.113.113/32\r\n# >>> zapret-app"), "{t}");
        let (out, ins) = split_block(&t);
        assert_eq!(out, vec!["203.0.113.113/32"]);
        assert_eq!(ins, vec!["1.1.1.0/24", "2.2.2.2"]);
        set_block(&p, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "203.0.113.113/32\r\n");
    }

    #[test]
    fn user_entries_add_remove() {
        let d = tempfile::tempdir().unwrap();
        ensure_user_lists(d.path()).unwrap();
        let p = general_user(d.path());
        assert!(user_entries(&p).is_empty());
        add_user_entries(&p, &["github.com".into(), "GitHub.com".into()]).unwrap();
        set_block(&p, &["t3.codes".into()]).unwrap();
        assert_eq!(user_entries(&p), vec!["github.com"]);
        remove_user_entry(&p, "github.com").unwrap();
        assert!(user_entries(&p).is_empty());
        let (_, ins) = split_block(&std::fs::read_to_string(&p).unwrap());
        assert_eq!(ins, vec!["t3.codes"]);
    }

    #[test]
    fn effective_exclude() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("lists")).unwrap();
        std::fs::write(d.path().join("lists/list-exclude.txt"), "steampowered.com\r\nepicgames.dev\r\nepicgames.com\r\nfoo.epicgames.com\r\n").unwrap();
        let name = write_effective_exclude(d.path(), &["epicgames.com".into(), "epicgames.dev".into()]).unwrap();
        assert_eq!(name.as_deref(), Some(EXCLUDE_APP_FILE));
        let t = std::fs::read_to_string(d.path().join("lists").join(EXCLUDE_APP_FILE)).unwrap();
        assert!(t.contains("steampowered.com") && !t.contains("epicgames"), "{t}");
        assert!(write_effective_exclude(d.path(), &[]).unwrap().is_none());
        assert!(!d.path().join("lists").join(EXCLUDE_APP_FILE).exists());
    }
}
