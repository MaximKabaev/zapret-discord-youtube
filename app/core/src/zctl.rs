//! Client for the macOS engine's control socket (zapretd from naladwepo/zapret-for-mac).
//!
//! JSON lines over a unix socket: one request object, then one response object
//! (`{"ok":true,"data":...}` or `{"ok":false,"error":"..."}`). The socket is root:admin 0660,
//! so an administrator account can drive the daemon without sudo.
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

pub const SOCKET: &str = "/var/run/zapret-mac.sock";
pub const PLIST: &str = "/Library/LaunchDaemons/io.zapretmac.zapretd.plist";
pub const LABEL: &str = "io.zapretmac.zapretd";

#[derive(Debug, Deserialize)]
struct Response {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    data: Option<serde_json::Value>,
    #[serde(default)]
    more: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct StatusData {
    pub version: String,
    pub running: bool,
    pub transport: String,
    pub transport_reason: String,
    pub strategy: String,
    pub strategy_path: String,
    pub ipset: String,
    pub hosts_entries: i64,
    pub data_dir: String,
    pub log_path: String,
    pub warnings: Vec<String>,
    pub unsupported: Vec<String>,
    pub pf: PfData,
    pub last_error: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PfData {
    pub enabled: bool,
    pub anchor_referenced: bool,
    pub rule_lines: i64,
    pub drift: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct UseData {
    pub strategy: String,
    pub restarted: bool,
    pub unsupported: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub severity: String,
    pub detail: String,
    pub fix: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct DoctorData {
    pub version: String,
    pub daemon_running: bool,
    pub checks: Vec<Check>,
    pub repaired: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct HostsData {
    pub applied: bool,
    pub entries: i64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct VersionData {
    pub version: String,
    pub binary: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LogChunk {
    pub lines: Vec<String>,
}

pub fn request_line(cmd: &str, args: &[(&str, &str)]) -> String {
    let mut m = serde_json::Map::new();
    m.insert("cmd".into(), cmd.into());
    if !args.is_empty() {
        let a: BTreeMap<&str, &str> = args.iter().copied().collect();
        m.insert("args".into(), serde_json::to_value(a).unwrap_or_default());
    }
    let mut s = serde_json::Value::Object(m).to_string();
    s.push('\n');
    s
}

fn parse_response(line: &str) -> Result<(Option<serde_json::Value>, bool), String> {
    let r: Response = serde_json::from_str(line.trim()).map_err(|e| format!("Bad reply from the zapret engine: {e}"))?;
    if !r.ok {
        return Err(r.error.unwrap_or_else(|| "The zapret engine refused the request".into()));
    }
    Ok((r.data, r.more))
}

pub fn socket_exists() -> bool {
    Path::new(SOCKET).exists()
}

/// One request, one (possibly multi-chunk) reply. Chunks are returned in order.
pub fn call_raw(cmd: &str, args: &[(&str, &str)], timeout: Duration) -> Result<Vec<serde_json::Value>, String> {
    let mut s = UnixStream::connect(SOCKET).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => "No access to the zapret engine. Your account must be an administrator.".to_string(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => "The zapret engine isn't running".to_string(),
        _ => format!("Can't reach the zapret engine: {e}"),
    })?;
    s.set_read_timeout(Some(timeout)).ok();
    s.set_write_timeout(Some(Duration::from_secs(5))).ok();
    s.write_all(request_line(cmd, args).as_bytes()).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut r = BufReader::new(s);
    loop {
        let mut line = String::new();
        let n = r.read_line(&mut line).map_err(|e| format!("The zapret engine didn't answer: {e}"))?;
        if n == 0 {
            break;
        }
        let (data, more) = parse_response(&line)?;
        if let Some(d) = data {
            out.push(d);
        }
        if !more {
            break;
        }
    }
    Ok(out)
}

pub fn call<T: DeserializeOwned + Default>(cmd: &str, args: &[(&str, &str)], timeout: Duration) -> Result<T, String> {
    let v = call_raw(cmd, args, timeout)?;
    match v.into_iter().last() {
        Some(d) => serde_json::from_value(d).map_err(|e| format!("Unexpected reply from the zapret engine: {e}")),
        None => Ok(T::default()),
    }
}

const T: Duration = Duration::from_secs(20);

pub fn status() -> Result<StatusData, String> {
    call("status", &[], Duration::from_secs(5))
}
pub fn start() -> Result<StatusData, String> {
    call("start", &[], T)
}
pub fn stop() -> Result<StatusData, String> {
    call("stop", &[], T)
}
pub fn reload() -> Result<StatusData, String> {
    call("reload", &[], T)
}
pub fn use_strategy(name: &str) -> Result<UseData, String> {
    call("use", &[("name", name)], T)
}
pub fn doctor(repair: bool) -> Result<DoctorData, String> {
    if repair {
        call("doctor", &[("repair", "1")], Duration::from_secs(60))
    } else {
        call("doctor", &[], Duration::from_secs(60))
    }
}
pub fn hosts_apply() -> Result<HostsData, String> {
    call("hosts-apply", &[], T)
}
pub fn version() -> Result<VersionData, String> {
    call("version", &[], Duration::from_secs(5))
}
pub fn log_tail(lines: usize) -> Result<Vec<String>, String> {
    let n = lines.to_string();
    let chunks = call_raw("logtail", &[("lines", &n)], Duration::from_secs(5))?;
    Ok(chunks
        .into_iter()
        .filter_map(|c| serde_json::from_value::<LogChunk>(c).ok())
        .flat_map(|c| c.lines)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format() {
        assert_eq!(request_line("status", &[]), "{\"cmd\":\"status\"}\n");
        assert_eq!(request_line("use", &[("name", "zapret-app")]), "{\"args\":{\"name\":\"zapret-app\"},\"cmd\":\"use\"}\n");
        let (d, more) = parse_response(r#"{"ok":true,"data":{"running":true,"strategy":"zapret-app","pf":{"enabled":true}}}"#).unwrap();
        let s: StatusData = serde_json::from_value(d.unwrap()).unwrap();
        assert!(s.running && s.pf.enabled && !more);
        assert_eq!(s.strategy, "zapret-app");
        assert_eq!(parse_response(r#"{"ok":false,"error":"nope"}"#).unwrap_err(), "nope");
        let (_, more) = parse_response(r#"{"ok":true,"data":{"lines":["a"]},"more":true}"#).unwrap();
        assert!(more);
    }
}
