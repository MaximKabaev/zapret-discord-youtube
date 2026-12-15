import type {
  ZapretApi,
  ZapretEvents,
  ApiEvents,
  Settings,
  Status,
  Strategy,
  Preset,
  TestProgress,
  LearnProgress,
  CustomEntries,
  DiagnosticCheck,
  LogLine,
  FakesInfo,
  ParsedEntry,
} from "./types";
import catalog from "../../presets.json";
const bus = new EventTarget();
export const mockEvents: ZapretEvents = {
  on(event, cb) {
    const listener = (e: Event) => cb((e as CustomEvent).detail);
    bus.addEventListener(event, listener);
    return () => bus.removeEventListener(event, listener);
  },
};
function emit<K extends keyof ApiEvents>(key: K, payload: ApiEvents[K]) {
  bus.dispatchEvent(new CustomEvent(key, { detail: structuredClone(payload) }));
}
const delay = (ms = 180) => new Promise((resolve) => setTimeout(resolve, ms));
const read = async <T>(data: T) => {
  await delay();
  return structuredClone(data);
};
const params = new URLSearchParams(location.search);
const mac = params.get("platform") === "macos";
const needsInstall = mac && params.has("firstRun");
const defaultStrategy = "general (ALT11)";
let settings: Settings = {
  strategy: defaultStrategy,
  gameFilter: {
    mode: "disabled",
    tcpPorts: "1024-65535",
    udpPorts: "1024-65535",
    udpAnyIp: false,
  },
  ipset: "loaded",
  youtubeWs: "disabled",
  autoUpdateCheck: true,
  app: {
    language: params.get("lang") === "en" ? "en" : "ru",
    theme: "system",
    closeToTray: true,
    launchAtLogin: false,
  },
};
let status: Status = {
  platform: mac ? "macos" : "windows",
  needsInstall,
  bypass: "off",
  mode: null,
  service: mac && !needsInstall ? "running" : "not_installed",
  windivert: mac && !needsInstall ? "stopped" : "not_installed",
  winwsRunning: false,
  installedStrategy: null,
  pendingRestart: false,
  error: null,
  isAdmin: true,
  zapretVersion: mac ? "zapret-for-mac v0.2.0" : "1.9.7",
  appVersion: "1.0.0",
  rootDir: mac ? "/Applications/Zapret.app" : "C:\\Zapret",
};
const logs: LogLine[] = [];
function log(
  text: string,
  source: LogLine["source"] = "app",
  level: LogLine["level"] = "info",
) {
  const line = { ts: new Date().toISOString(), text, source, level };
  logs.push(line);
  emit("log", line);
}
log("Zapret started");
log("Loaded settings and user lists");
log(
  mac
    ? needsInstall
      ? "Engine is not installed"
      : "Engine ready"
    : "Service is not installed",
  "service",
);
function change(patch: Partial<Status>) {
  status = { ...status, ...patch };
  emit("status", status);
  return status;
}
function dirty() {
  if (status.bypass === "on") change({ pendingRestart: true });
  log("Configuration updated");
}
async function power(on: boolean, manual?: string) {
  change({
    bypass: on ? "starting" : "stopping",
    service: mac ? status.service : on ? "start_pending" : "stop_pending",
  });
  await delay(560);
  if (mac)
    log(on ? "Started packet filter" : "Stopped packet filter", "service");
  else log(on ? "Started winws2" : "Stopped winws2", "winws");
  return change({
    bypass: on ? "on" : "off",
    mode: on ? (manual ? "manual" : "service") : null,
    needsInstall: !on && status.needsInstall,
    service: mac
      ? on
        ? "running"
        : status.service
      : on && !manual
        ? "running"
        : "not_installed",
    windivert: on
      ? "running"
      : mac && !status.needsInstall
        ? "stopped"
        : "not_installed",
    installedStrategy: on && !manual ? settings.strategy : null,
    pendingRestart: false,
    winwsRunning: on,
  });
}
const strategies: Strategy[] = [
  "",
  ...Array.from({ length: mac ? 12 : 14 }, (_, i) => "ALT" + (i ? i + 1 : "")),
  "EXP",
  "FAKE TLS AUTO",
  "FAKE TLS AUTO ALT",
  "FAKE TLS AUTO ALT2",
  "FAKE TLS AUTO ALT3",
  ...(!mac ? ["FAKE TLS AUTO ALT4"] : []),
  "SIMPLE FAKE",
  "SIMPLE FAKE ALT",
  "SIMPLE FAKE ALT2",
].map((name, i) => ({
  id: name ? "general (" + name + ")" : "general",
  label: name.replace(/(\d+)/, " $1") || "Default",
  menuIndex: i + 1,
  family: !name
    ? "general"
    : name.startsWith("ALT")
      ? "alt"
      : name.startsWith("FAKE")
        ? "fake-tls"
        : name.startsWith("SIMPLE")
          ? "simple-fake"
          : "experimental",
  profiles: [
    "Domain Quic",
    "Discord Voice",
    "Discord Media",
    "Youtube",
    "Domain TLS",
    "IP Quic",
    "IP TLS",
    "GameFilter TCP",
    "GameFilter UDP",
  ],
  parseError: null,
  lastTest: null,
  recommended: false,
}));
if (mac) {
  strategies.push({
    ...strategies[0],
    id: "cloud-gaming",
    label: "Cloud gaming",
    menuIndex: strategies.length + 1,
  });
}
let test: TestProgress = {
  running: false,
  kind: "standard",
  current: 0,
  total: 0,
  currentStrategyId: null,
  results: [],
  ranking: null,
  error: null,
};
let learn: LearnProgress = {
  running: false,
  processName: null,
  secondsLeft: 0,
  domains: [],
  ips: [],
  error: null,
};
const processes = (
  mac
    ? ["Discord", "Safari", "Steam", "Code"]
    : ["Discord", "chrome", "TslGame", "steam", "Code"]
).map((name, i) => ({
  name: mac ? name : name + ".exe",
  title: name,
  pid: 1350 + i,
}));
const presets = catalog.presets.map((p) => ({
  ...p,
  descriptionRu: p.descriptionRu ?? null,
  tipsRu: p.tipsRu ?? [],
  enabled: p.builtin || ["github", "cloudflare"].includes(p.id),
})) as Preset[];
const entries: CustomEntries = {
  domains: [],
  excludedDomains: [],
  ips: [],
  excludedIps: [],
};
function parse(input: string): ParsedEntry {
  let value: string | null = null,
    kind: ParsedEntry["kind"] = null;
  try {
    if (/^([0-9]{1,3}\.){3}\d{1,3}(\/\d{1,2})?$/.test(input)) {
      const [addr, bits = "32"] = input.split("/");
      if (+bits <= 32 && addr.split(".").every((x) => +x <= 255)) {
        kind = "ip";
        value = input;
      }
    } else {
      const host = new URL(input.includes("://") ? input : "https://" + input)
        .hostname;
      if (host.includes(".") || host.includes(":")) {
        value = host;
        kind = /^[\d.]+$|:/.test(host) ? "ip" : "domain";
      }
    }
  } catch {}
  return {
    input,
    value,
    kind,
    error: value ? null : "Invalid address",
    alreadyCovered:
      !!value &&
      [
        ...entries.domains,
        ...entries.ips,
        "youtube.com",
        "discord.com",
        ...presets.filter((p) => p.enabled).flatMap((p) => p.domains),
      ].some((d) => value === d || value.endsWith("." + d)),
  };
}
const fakes: FakesInfo = mac
  ? { options: [], discordUdp: null, gameUdp: null }
  : {
      options: ["quic_initial_www_google_com", "stun", "discord"],
      discordUdp: "discord",
      gameUdp: "stun",
    };
const fixed = new Set<string>();
function diagnostics(): DiagnosticCheck[] {
  const en = settings.app.language === "en";
  if (mac) {
    const checks: DiagnosticCheck[] = [
      {
        id: "engine",
        title: en ? "Network engine" : "Сетевой движок",
        detail: status.needsInstall
          ? en
            ? "Installs when you first turn on bypass"
            : "Установится при первом включении обхода"
          : "zapretd",
        status: status.needsInstall ? "warn" : "ok",
        fixId: null,
        fixLabel: null,
        link: null,
      },
    ];
    if (!status.needsInstall) {
      const repair = !fixed.has("repair");
      checks.push({
        id: "engine-1",
        title: en ? "Packet filter" : "Пакетный фильтр",
        detail: repair
          ? en
            ? "Filter rules need a refresh"
            : "Нужно обновить правила фильтра"
          : "pf + BPF",
        status: repair ? "warn" : "ok",
        fixId: repair ? "repair" : null,
        fixLabel: repair ? "Repair" : null,
        link: null,
      });
    }
    return checks;
  }
  return ["Windows", "WinDivert", "DNS", "Discord", "GoodbyeDPI"].map(
    (title, i) => {
      const ok = i < 3 || fixed.has(title);
      return {
        id: title,
        title,
        status: ok ? "ok" : i === 3 ? "warn" : "fail",
        detail: ok
          ? en
            ? "No issues found"
            : "Проблем нет"
          : i === 3
            ? en
              ? "Cache may be outdated"
              : "Кэш мог устареть"
            : en
              ? "Conflicting service detected"
              : "Обнаружена конфликтующая служба",
        fixId: ok ? null : title,
        fixLabel: null,
        link: null,
      };
    },
  );
}
let hosts = false;
export const mockApi: ZapretApi = {
  getStatus: () => read(status),
  turnOn: () => power(true),
  turnOff: () => power(false),
  async uninstallEngine() {
    if (!mac) return power(false);
    await delay();
    log("Removed network engine", "service");
    return change({
      needsInstall: true,
      bypass: "off",
      mode: null,
      service: "not_installed",
      windivert: "not_installed",
      winwsRunning: false,
      installedStrategy: null,
      pendingRestart: false,
      error: null,
    });
  },
  applyChanges: () => power(true),
  tryStrategy: (id) => power(true, id),
  stopTry: () => power(false),
  listStrategies: () => read(strategies),
  getSettings: () => read(settings),
  async updateSettings(p) {
    settings = {
      ...settings,
      ...p,
      app: { ...settings.app, ...p.app },
      gameFilter: { ...settings.gameFilter, ...p.gameFilter },
    };
    if (Object.keys(p).some((k) => k !== "app" && k !== "autoUpdateCheck"))
      dirty();
    return read(settings);
  },
  getFakes: () => read(fakes),
  setFake(k, name) {
    fakes[k] = name;
    dirty();
    return read(fakes);
  },
  listPresets: () => read(presets),
  async setPresetEnabled(id, enabled) {
    const p = presets.find((x) => x.id === id)!;
    p.enabled = enabled;
    if (enabled) {
      const { gameFilter, ipset, udpAnyIp } = p.requires;
      settings = {
        ...settings,
        ipset: ipset ?? settings.ipset,
        gameFilter: {
          ...settings.gameFilter,
          mode: gameFilter ?? settings.gameFilter.mode,
          udpAnyIp: udpAnyIp ?? settings.gameFilter.udpAnyIp,
        },
      };
    }
    dirty();
    return read({ settings, presets });
  },
  getCustomEntries: () => read(entries),
  parseEntries: (s) =>
    read(
      s
        .trim()
        .split(/[\s,;]+/)
        .filter(Boolean)
        .map(parse),
    ),
  addEntries(values, list) {
    for (const value of values) {
      const ip = parse(value).kind === "ip";
      const arr =
        list === "exclude"
          ? ip
            ? entries.excludedIps
            : entries.excludedDomains
          : ip
            ? entries.ips
            : entries.domains;
      if (!arr.includes(value)) arr.push(value);
    }
    dirty();
    return read(entries);
  },
  removeEntry(value, list) {
    for (const key of (list === "exclude"
      ? ["excludedDomains", "excludedIps"]
      : ["domains", "ips"]) as (keyof CustomEntries)[])
      entries[key] = entries[key].filter((v) => v !== value);
    dirty();
    return read(entries);
  },
  getTestProgress: () => read(test),
  async startTests({ kind, strategies: ids }) {
    await delay();
    if (status.bypass === "on") await power(false);
    const queue = strategies.filter((s) => !ids.length || ids.includes(s.id));
    test = {
      kind,
      current: 1,
      total: queue.length,
      running: true,
      currentStrategyId: queue[0].id,
      results: [],
      ranking: null,
      error: null,
    };
    emit("test-progress", test);
    log("Strategy test started");
    const timer = setInterval(() => {
      const i = test.results.length,
        s = queue[i],
        score = s.id === defaultStrategy ? 1 : ((i * 7) % 11) / 12;
      test.results.push({
        strategyId: s.id,
        score,
        testedAt: new Date().toISOString(),
        verdict: score >= 0.8 ? "works" : score >= 0.3 ? "partial" : "fails",
        services: ["Discord", "YouTube", "Google", "Cloudflare"].map(
          (name, j) => ({
            name,
            result:
              score >= 0.8 || score > 0.2 * j + 0.2
                ? "ok"
                : score > 0.2 * j
                  ? "partial"
                  : "fail",
          }),
        ),
      });
      if (!queue[i + 1]) {
        clearInterval(timer);
        test.running = false;
        test.ranking = [...test.results]
          .sort((a, b) => b.score - a.score)
          .map((r) => r.strategyId);
        for (const item of strategies) {
          item.recommended = item.id === test.ranking[0];
          item.lastTest =
            test.results.find((r) => r.strategyId === item.id) ?? null;
        }
        log("Strategy test completed");
      } else test.current++;
      test.currentStrategyId = queue[i + 1]?.id ?? null;
      emit("test-progress", test);
    }, 420);
    cancelTest = () => clearInterval(timer);
  },
  async cancelTests() {
    cancelTest();
    test.running = false;
    emit("test-progress", test);
    await delay();
  },
  listProcesses: () => read(processes),
  getLearnProgress: () => read(learn),
  async startLearn(pid, seconds) {
    await delay();
    learn = {
      running: true,
      secondsLeft: seconds,
      processName: processes.find((p) => p.pid === pid)!.name,
      domains: [],
      ips: [],
      error: null,
    };
    emit("learn-progress", learn);
    const timer = setInterval(() => {
      learn.secondsLeft--;
      if (!mac && !learn.domains.length)
        learn.domains = [
          { value: "cdn.example.org", alreadyCovered: false },
          { value: "discord.com", alreadyCovered: true },
        ];
      if (learn.secondsLeft <= seconds - 2)
        learn.ips = [{ value: "192.0.2.17", alreadyCovered: false }];
      if (!learn.secondsLeft) {
        clearInterval(timer);
        learn.running = false;
      }
      emit("learn-progress", learn);
    }, 1000);
    cancelLearn = () => clearInterval(timer);
  },
  async stopLearn() {
    cancelLearn();
    learn.running = false;
    emit("learn-progress", learn);
    await delay();
  },
  runDiagnostics: () => read(diagnostics()),
  applyFix(id) {
    fixed.add(id);
    log("Fixed " + id);
    return read(diagnostics());
  },
  clearDiscordCache() {
    fixed.add("Discord");
    return read(["Discord cache cleared"]);
  },
  checkUpdates: () =>
    read({
      current: status.appVersion,
      latest: "1.1.0",
      hasUpdate: true,
      releaseUrl:
        "https://github.com/MaximKabaev/zapret-discord-youtube/releases/latest",
      error: null,
    }),
  async updateIpsetList() {
    dirty();
    await delay();
  },
  checkHosts: () =>
    read({
      upToDate: hosts,
      missingLines: hosts ? [] : ["192.0.2.1 example.org"],
      error: null,
    }),
  applyHosts() {
    hosts = true;
    return mockApi.checkHosts();
  },
  getLogs: () => read(logs),
  async openExternal(url) {
    window.open(url, "_blank", "noopener");
    await delay();
  },
  async openFolder(which) {
    log("Open " + which);
    await delay();
  },
};
let cancelTest = () => {},
  cancelLearn = () => {};
