//! Serde types mirroring `app/src/api/types.ts`. Field names are camelCase on the wire.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Running,
    Stopped,
    StartPending,
    StopPending,
    NotInstalled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BypassState {
    Off,
    On,
    Starting,
    Stopping,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunMode {
    Service,
    Manual,
    External,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub bypass: BypassState,
    pub mode: Option<RunMode>,
    pub service: ServiceState,
    pub windivert: ServiceState,
    pub winws_running: bool,
    pub installed_strategy: Option<String>,
    pub pending_restart: bool,
    pub error: Option<String>,
    pub is_admin: bool,
    pub zapret_version: String,
    pub app_version: String,
    pub root_dir: String,
    /// "windows" or "macos". The UI hides features a platform doesn't have.
    pub platform: String,
    /// Mac only: the background engine isn't installed yet (the first Turn on asks for the password).
    #[serde(default)]
    pub needs_install: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StrategyFamily {
    General,
    Alt,
    FakeTls,
    SimpleFake,
    Experimental,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Strategy {
    pub id: String,
    pub label: String,
    pub family: StrategyFamily,
    pub menu_index: usize,
    pub profiles: Vec<String>,
    pub parse_error: Option<String>,
    pub last_test: Option<StrategyTestResult>,
    pub recommended: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Works,
    Partial,
    Fails,
    DidNotStart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceResult {
    Ok,
    Partial,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceCheck {
    pub name: String,
    pub result: ServiceResult,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrategyTestResult {
    pub strategy_id: String,
    pub tested_at: String,
    pub verdict: Verdict,
    pub score: f64,
    pub services: Vec<ServiceCheck>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestKind {
    Standard,
    Dpi,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRunOptions {
    pub strategies: Vec<String>,
    pub kind: TestKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestProgress {
    pub running: bool,
    pub kind: TestKind,
    pub current: usize,
    pub total: usize,
    pub current_strategy_id: Option<String>,
    pub results: Vec<StrategyTestResult>,
    pub ranking: Option<Vec<String>>,
    pub error: Option<String>,
}

impl Default for TestProgress {
    fn default() -> Self {
        Self {
            running: false,
            kind: TestKind::Standard,
            current: 0,
            total: 0,
            current_strategy_id: None,
            results: vec![],
            ranking: None,
            error: None,
        }
    }
}

// ---------- settings ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameFilterMode {
    Disabled,
    All,
    Tcp,
    Udp,
}

impl GameFilterMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::All => "all",
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
    pub fn has_tcp(self) -> bool {
        matches!(self, Self::All | Self::Tcp)
    }
    pub fn has_udp(self) -> bool {
        matches!(self, Self::All | Self::Udp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IpsetMode {
    None,
    Loaded,
    Any,
}

impl IpsetMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Loaded => "loaded",
            Self::Any => "any",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum YoutubeWsMode {
    Disabled,
    WsFake,
    WsDisorder,
    WsDisorder2,
}

impl YoutubeWsMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::WsFake => "ws-fake",
            Self::WsDisorder => "ws-disorder",
            Self::WsDisorder2 => "ws-disorder2",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "disabled" => Some(Self::Disabled),
            "ws-fake" => Some(Self::WsFake),
            "ws-disorder" => Some(Self::WsDisorder),
            "ws-disorder2" => Some(Self::WsDisorder2),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameFilter {
    pub mode: GameFilterMode,
    pub tcp_ports: String,
    pub udp_ports: String,
    pub udp_any_ip: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPrefs {
    pub language: String,
    pub theme: String,
    pub close_to_tray: bool,
    pub launch_at_login: bool,
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self { language: "ru".into(), theme: "system".into(), close_to_tray: true, launch_at_login: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub strategy: Option<String>,
    pub game_filter: GameFilter,
    pub ipset: IpsetMode,
    pub youtube_ws: YoutubeWsMode,
    pub auto_update_check: bool,
    pub app: AppPrefs,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameFilterPatch {
    pub mode: Option<GameFilterMode>,
    pub tcp_ports: Option<String>,
    pub udp_ports: Option<String>,
    pub udp_any_ip: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPrefsPatch {
    pub language: Option<String>,
    pub theme: Option<String>,
    pub close_to_tray: Option<bool>,
    pub launch_at_login: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    #[serde(default, deserialize_with = "double_option")]
    pub strategy: Option<Option<String>>,
    pub game_filter: Option<GameFilterPatch>,
    pub ipset: Option<IpsetMode>,
    pub youtube_ws: Option<YoutubeWsMode>,
    pub auto_update_check: Option<bool>,
    pub app: Option<AppPrefsPatch>,
}

fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FakesInfo {
    pub options: Vec<String>,
    pub discord_udp: Option<String>,
    pub game_udp: Option<String>,
}

// ---------- presets & entries ----------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetRequires {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_filter: Option<GameFilterMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipset: Option<IpsetMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub udp_any_ip: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub category: String,
    pub icon: String,
    pub description: String,
    pub builtin: bool,
    pub confidence: String,
    pub domains: Vec<String>,
    pub ip_ranges: Vec<String>,
    #[serde(default)]
    pub requires: PresetRequires,
    #[serde(default)]
    pub unexclude: Vec<String>,
    #[serde(default)]
    pub tips: Vec<String>,
    #[serde(default)]
    pub description_ru: Option<String>,
    #[serde(default)]
    pub tips_ru: Vec<String>,
    #[serde(default, skip_serializing)]
    pub dynamic_ip_source: Option<String>,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CustomEntries {
    pub domains: Vec<String>,
    pub excluded_domains: Vec<String>,
    pub ips: Vec<String>,
    pub excluded_ips: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    Domain,
    Ip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedEntry {
    pub input: String,
    pub value: Option<String>,
    pub kind: Option<EntryKind>,
    pub error: Option<String>,
    pub already_covered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningProcess {
    pub pid: u32,
    pub name: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LearnItem {
    pub value: String,
    pub already_covered: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LearnProgress {
    pub running: bool,
    pub process_name: Option<String>,
    pub seconds_left: u32,
    pub domains: Vec<LearnItem>,
    pub ips: Vec<LearnItem>,
    pub error: Option<String>,
}

// ---------- tools ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticCheck {
    pub id: String,
    pub title: String,
    pub status: CheckStatus,
    pub detail: String,
    pub fix_id: Option<String>,
    pub fix_label: Option<String>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub has_update: bool,
    pub release_url: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostsInfo {
    pub up_to_date: bool,
    pub missing_lines: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogSource {
    App,
    Winws,
    Service,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub ts: String,
    pub level: LogLevel,
    pub source: LogSource,
    pub text: String,
}
