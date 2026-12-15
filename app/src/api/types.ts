/**
 * UI <-> backend contract. The Rust side (src-tauri/src/commands.rs) implements
 * every method of `ZapretApi` as a Tauri command with the snake_case name given in
 * the comment, and emits the events in `ApiEvents`. The UI must only talk to the
 * backend through this interface (see ./index.ts), so it runs unchanged on the
 * mock (browser dev) and on the real app.
 *
 * Do not change this file without updating both sides.
 */

// ---------- status ----------

export type ServiceState =
  | "running"
  | "stopped"
  | "start_pending"
  | "stop_pending"
  | "not_installed";

/** Overall state the big power button shows. */
export type BypassState = "off" | "on" | "starting" | "stopping" | "error";

export interface Status {
  bypass: BypassState;
  /** How the bypass is running right now: as the "zapret" Windows service, a manual run started by the app, or another tool (e.g. a general*.bat window). */
  mode: "service" | "manual" | "external" | null;
  service: ServiceState;
  windivert: ServiceState;
  winwsRunning: boolean;
  /** Strategy id the installed service was created from (registry), null if none. */
  installedStrategy: string | null;
  /** Settings or lists changed since the service was installed; reinstall needed to apply. */
  pendingRestart: boolean;
  /** Short reason when bypass === "error". */
  error: string | null;
  isAdmin: boolean;
  zapretVersion: string;
  appVersion: string;
  rootDir: string;
  /**
   * "windows": winws2 + WinDivert, the "zapret" Windows service (service/windivert below are real services).
   * "macos": zapretd daemon from zapret-for-mac. `service` = the daemon (running / stopped / not_installed),
   * `windivert` = its packet datapath (pf + BPF). No fakes, no YouTube WS, no TCP timestamps there.
   */
  platform: "windows" | "macos";
  /** macOS: the engine isn't installed yet; the first Turn on asks for the Mac password once. Always false on Windows. */
  needsInstall: boolean;
}

// ---------- strategies ----------

export type StrategyFamily = "general" | "alt" | "fake-tls" | "simple-fake" | "experimental";

export interface Strategy {
  /** File name without ".bat", e.g. "general (ALT11)". Stable id. */
  id: string;
  /** Short display name, e.g. "ALT 11", "Fake TLS Auto 2", "Default". */
  label: string;
  family: StrategyFamily;
  /** Position in service.bat's "Install Service" menu (1-based). Shown only as secondary info. */
  menuIndex: number;
  /** Profile names inside the strategy (--name=...), e.g. "Discord Voice", "Youtube". */
  profiles: string[];
  /** Set when the .bat couldn't be parsed; the strategy can't be used. */
  parseError: string | null;
  /** Latest test result for this strategy, if it was ever tested. */
  lastTest: StrategyTestResult | null;
  /** True for the best strategy of the latest test run. */
  recommended: boolean;
}

/** Test result in human terms. The UI should show verdicts and checkmarks, not ms/percentages. */
export interface StrategyTestResult {
  strategyId: string;
  testedAt: string; // ISO date
  verdict: "works" | "partial" | "fails" | "did_not_start";
  /** 0..1, used only for ranking/sorting. Don't display as a number. */
  score: number;
  /** Per service group from utils/targets.txt ("Discord", "YouTube", "Google", "Cloudflare", ...). */
  services: { name: string; result: "ok" | "partial" | "fail" }[];
}

export interface TestRunOptions {
  /** Strategy ids to test; empty = all. */
  strategies: string[];
  /** "standard" = sites from utils/targets.txt. "dpi" = provider DPI checkers. */
  kind: "standard" | "dpi";
}

export interface TestProgress {
  running: boolean;
  kind: "standard" | "dpi";
  /** 1-based index of the strategy being tested, and total count. */
  current: number;
  total: number;
  currentStrategyId: string | null;
  /** Results so far, in test order. */
  results: StrategyTestResult[];
  /** Set when the run finished: ids sorted best first. */
  ranking: string[] | null;
  error: string | null;
}

// ---------- settings ----------

export type GameFilterMode = "disabled" | "all" | "tcp" | "udp";
export type IpsetMode = "none" | "loaded" | "any";
export type YoutubeWsMode = "disabled" | "ws-fake" | "ws-disorder" | "ws-disorder2";

export interface Settings {
  /** Strategy to use whenever the bypass is turned on. */
  strategy: string | null;
  gameFilter: {
    mode: GameFilterMode;
    /** Port list like "1024-65535" or "1024-1934,1936-65535". */
    tcpPorts: string;
    udpPorts: string;
    /** Game UDP goes through the bypass for ANY server IP, not only IPs in the IP list.
     *  Needed for games on cloud servers with changing IPs (WARDOGS, Fortnite…). Only affects UDP ports in udpPorts. */
    udpAnyIp: boolean;
  };
  ipset: IpsetMode;
  youtubeWs: YoutubeWsMode;
  autoUpdateCheck: boolean;
  /** App-only settings */
  app: {
    language: "ru" | "en";
    theme: "system" | "dark" | "light";
    closeToTray: boolean;
    launchAtLogin: boolean;
  };
}

/** Deep-partial patch for updateSettings. */
export type SettingsPatch = {
  strategy?: string | null;
  gameFilter?: Partial<Settings["gameFilter"]>;
  ipset?: IpsetMode;
  youtubeWs?: YoutubeWsMode;
  autoUpdateCheck?: boolean;
  app?: Partial<Settings["app"]>;
};

export interface FakesInfo {
  /** Names of .bin files in bin/ that can be used as fakes (without ".bin"). */
  options: string[];
  discordUdp: string | null;
  gameUdp: string | null;
}

// ---------- apps & sites ----------

export type PresetCategory = "media" | "chat" | "web" | "dev" | "game";

export interface Preset {
  id: string;
  name: string;
  category: PresetCategory;
  /** Icon key; UI maps it to a logo (simple-icons) or a letter avatar fallback. */
  icon: string;
  description: string;
  /** Already covered by upstream lists; always on, toggle disabled. */
  builtin: boolean;
  confidence: "verified" | "best-effort";
  domains: string[];
  ipRanges: string[];
  /** Settings this preset needs; enabling the preset turns them on. */
  requires: { gameFilter?: "all" | "tcp" | "udp"; ipset?: "loaded"; udpAnyIp?: boolean };
  /** Domains removed from the built-in exclude list while this preset is on (e.g. epicgames.dev for WARDOGS). */
  unexclude: string[];
  /** Short tips shown under the preset (plain text). */
  tips: string[];
  /** Russian description/tips when available (fall back to the English ones). */
  descriptionRu: string | null;
  tipsRu: string[];
  enabled: boolean;
}

/** Entries the user added by hand (outside presets). */
export interface CustomEntries {
  /** Domains to bypass (list-general-user.txt). */
  domains: string[];
  /** Domains to never touch (list-exclude-user.txt). */
  excludedDomains: string[];
  /** IPs/subnets to bypass (managed block in ipset-all.txt). */
  ips: string[];
  /** IPs/subnets to never touch (ipset-exclude-user.txt). */
  excludedIps: string[];
}

export type EntryKind = "domain" | "ip";

/** Result of parsing free text the user pasted ("https://foo.com/x", "1.2.3.0/24", ...). */
export interface ParsedEntry {
  input: string;
  value: string | null; // normalized domain or IP/CIDR; null if invalid
  kind: EntryKind | null;
  error: string | null;
  /** Already covered by a built-in list or an enabled preset. */
  alreadyCovered: boolean;
}

export interface RunningProcess {
  pid: number;
  name: string; // exe name, e.g. "TslGame.exe"
  title: string | null; // main window title if any
}

export interface LearnProgress {
  running: boolean;
  processName: string | null;
  secondsLeft: number;
  domains: { value: string; alreadyCovered: boolean }[];
  ips: { value: string; alreadyCovered: boolean }[];
  error: string | null;
}

// ---------- tools ----------

export type CheckStatus = "ok" | "warn" | "fail";

export interface DiagnosticCheck {
  id: string;
  title: string;
  status: CheckStatus;
  detail: string;
  /** If set, the UI shows a "Fix" button that calls applyFix(fixId). */
  fixId: string | null;
  fixLabel: string | null;
  link: string | null;
}

/** App update check: `current` is the app version, `latest` the newest GitHub release (the release bundles the engine). */
export interface UpdateInfo {
  current: string;
  latest: string | null;
  hasUpdate: boolean;
  releaseUrl: string;
  error: string | null;
}

export interface HostsInfo {
  upToDate: boolean;
  /** Lines from the repo hosts block that are missing locally. */
  missingLines: string[];
  error: string | null;
}

export interface LogLine {
  ts: string; // ISO
  level: "info" | "warn" | "error";
  source: "app" | "winws" | "service";
  text: string;
}

// ---------- the API ----------

export interface ZapretApi {
  // status & control
  getStatus(): Promise<Status>; // get_status
  /** Turn bypass on with settings.strategy: installs & starts the "zapret" service (same as service.bat Install Service). */
  turnOn(): Promise<Status>; // turn_on
  /** Turn bypass off: removes the service and WinDivert (same as service.bat Remove Services). */
  turnOff(): Promise<Status>; // turn_off
  /** Reinstall the service so pending settings take effect. */
  applyChanges(): Promise<Status>; // apply_changes

  // strategies & tests
  listStrategies(): Promise<Strategy[]>; // list_strategies
  /** Run one strategy temporarily (no service) to try it out; stops any other bypass first. */
  tryStrategy(id: string): Promise<Status>; // try_strategy
  stopTry(): Promise<Status>; // stop_try
  startTests(opts: TestRunOptions): Promise<void>; // start_tests
  cancelTests(): Promise<void>; // cancel_tests
  getTestProgress(): Promise<TestProgress>; // get_test_progress

  // settings
  getSettings(): Promise<Settings>; // get_settings
  updateSettings(patch: SettingsPatch): Promise<Settings>; // update_settings
  getFakes(): Promise<FakesInfo>; // get_fakes
  setFake(kind: "discordUdp" | "gameUdp", name: string): Promise<FakesInfo>; // set_fake

  // apps & sites
  listPresets(): Promise<Preset[]>; // list_presets
  /** Enabling may also change settings (preset.requires); returns the new settings too. */
  setPresetEnabled(id: string, enabled: boolean): Promise<{ presets: Preset[]; settings: Settings }>; // set_preset_enabled
  getCustomEntries(): Promise<CustomEntries>; // get_custom_entries
  parseEntries(text: string): Promise<ParsedEntry[]>; // parse_entries
  addEntries(values: string[], list: "bypass" | "exclude"): Promise<CustomEntries>; // add_entries
  removeEntry(value: string, list: "bypass" | "exclude"): Promise<CustomEntries>; // remove_entry
  listProcesses(): Promise<RunningProcess[]>; // list_processes
  /** Watch what a running app connects to for `seconds` (DNS cache + TCP connections). */
  startLearn(pid: number, seconds: number): Promise<void>; // start_learn
  stopLearn(): Promise<void>; // stop_learn
  getLearnProgress(): Promise<LearnProgress>; // get_learn_progress

  // tools
  runDiagnostics(): Promise<DiagnosticCheck[]>; // run_diagnostics
  applyFix(fixId: string): Promise<DiagnosticCheck[]>; // apply_fix
  clearDiscordCache(): Promise<string[]>; // clear_discord_cache (returns human-readable lines)
  checkUpdates(): Promise<UpdateInfo>; // check_updates
  updateIpsetList(): Promise<void>; // update_ipset_list
  checkHosts(): Promise<HostsInfo>; // check_hosts
  /** Appends/replaces the zapret block in the Windows hosts file (backup first). */
  applyHosts(): Promise<HostsInfo>; // apply_hosts
  getLogs(): Promise<LogLine[]>; // get_logs
  /** macOS: remove the engine daemon from this Mac (password prompt). Windows: same as turnOff. */
  uninstallEngine(): Promise<Status>; // uninstall_engine
  openExternal(url: string): Promise<void>; // open_external
  openFolder(which: "root" | "lists" | "results"): Promise<void>; // open_folder
}

/** Push events from the backend (Tauri `emit`). Payload types by event name. */
export interface ApiEvents {
  status: Status;
  "test-progress": TestProgress;
  "learn-progress": LearnProgress;
  log: LogLine;
}

export type Unsubscribe = () => void;

export interface ZapretEvents {
  on<K extends keyof ApiEvents>(event: K, cb: (payload: ApiEvents[K]) => void): Unsubscribe;
}
