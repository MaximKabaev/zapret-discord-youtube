import { createPortal } from "react-dom";
import { useState, useEffect, useRef } from "react";
import {
  House,
  Layers,
  LayoutGrid,
  Settings2,
  Stethoscope,
  RefreshCw,
  ScrollText,
  Power,
  ChevronRight,
  TriangleAlert,
  Check,
  LoaderCircle,
  X,
  Activity,
  ArrowUpRight,
  ShieldCheck,
} from "lucide-react";
import {
  api,
  events,
  type Status,
  type Settings,
  type Strategy,
  type DiagnosticCheck,
  type Preset,
  type TestProgress,
  type SettingsPatch,
  type CustomEntries,
} from "./api";
import {
  pages,
  translate,
  label,
  Logo,
  Result,
  Modal,
  type Page,
  type Run,
} from "./ui";
import Apps from "./Apps";
import Preferences from "./Preferences";
import Tools from "./Tools";
import "@fontsource-variable/inter/index.css";
import "./App.css";
const icons = {
  home: House,
  strategy: Layers,
  apps: LayoutGrid,
  settings: Settings2,
  diagnostics: Stethoscope,
  updates: RefreshCw,
  logs: ScrollText,
};
const waves = (
  <svg
    className="waves"
    preserveAspectRatio="none"
    viewBox="0 0 900 300"
    aria-hidden="true"
  >
    {Array.from({ length: 35 }, (_, i) => (
      <path
        key={i}
        d={`M-10 ${80 + i * 4} C140 ${270 - i * 5} 210 ${-60 + i * 7} 450 150 S750 ${310 - i * 7} 910 ${60 + i * 4}`}
      />
    ))}
  </svg>
);
export default function App() {
  const [page, go] = useState<Page>("home"),
    [status, S] = useState<Status>(),
    [settings, U] = useState<Settings>(),
    [strategies, A] = useState<Strategy[]>([]),
    [presets, P] = useState<Preset[]>([]),
    [entries, E] = useState<CustomEntries>(),
    [checks, C] = useState<DiagnosticCheck[]>([]),
    [test, T] = useState<TestProgress>(),
    [busy, B] = useState(false),
    [toast, N] = useState(""),
    [kind, K] = useState<TestProgress["kind"]>("standard"),
    [confirm, D] = useState(false);
  const lock = useRef(false),
    main = useRef<HTMLElement>(null);
  const lang = settings?.app.language ?? "ru",
    t = translate(lang),
    title = (p: Page) => pages[p][lang === "ru" ? 0 : 1];
  const run: Run = async (action, message) => {
    if (lock.current) return;
    lock.current = true;
    B(true);
    N("");
    try {
      await action();
      if (message) N(message);
    } catch (e) {
      N(String(e));
    } finally {
      lock.current = false;
      B(false);
    }
  };
  const refresh = async () => S(await api.getStatus());
  const init = () =>
    run(async () => {
      const [s, u, a, p, e, testState] = await Promise.all([
        api.getStatus(),
        api.getSettings(),
        api.listStrategies(),
        api.listPresets(),
        api.getCustomEntries(),
        api.getTestProgress(),
      ]);
      S(s);
      U(u);
      A(a);
      P(p);
      E(e);
      T(testState);
      K(testState.kind);
    });
  useEffect(() => {
    void init();
    const subs = [
      events.on("status", S),
      events.on("test-progress", (v) => {
        T(v);
        if (v.error) N(v.error);
        if (!v.running) {
          api
            .listStrategies()
            .then(A)
            .catch((e) => N(String(e)));
          refresh().catch((e) => N(String(e)));
        }
      }),
    ];
    return () => subs.forEach((f) => f());
  }, []);
  useEffect(() => {
    if (!status) return;
    let current = true;
    api
      .runDiagnostics()
      .then((checks) => {
        if (current) C(checks);
      })
      .catch((e) => {
        if (current) N(String(e));
      });
    return () => {
      current = false;
    };
  }, [status?.needsInstall, lang]);
  useEffect(() => {
    document.documentElement.lang = lang;
    document.documentElement.dataset.theme = settings?.app.theme ?? "system";
  }, [settings, lang]);
  useEffect(() => {
    main.current?.scrollTo(0, 0);
  }, [page]);
  useEffect(() => {
    const timer = setTimeout(() => N(""), 5500);
    return () => clearTimeout(timer);
  }, [toast]);
  if (!settings || !status || !entries || !test)
    return (
      <div className="loading">
        {busy ? (
          <LoaderCircle className="spin" />
        ) : (
          <>
            {toast}
            <button onClick={init}>{t("Повторить", "Retry")}</button>
          </>
        )}
      </div>
    );
  const save = (patch: SettingsPatch) =>
    run(async () => {
      U(await api.updateSettings(patch));
      await refresh();
    });
  const { bypass, service, windivert, pendingRestart } = status;
  const mac = status.platform === "macos",
    on = bypass === "on",
    changing = bypass === "starting" || bypass === "stopping",
    selected = strategies.find((s) => s.id === settings.strategy),
    active =
      strategies.find((s) => s.id === status.installedStrategy) ?? selected;
  const states = {
    on: t("Обход включён", "Bypass on"),
    off: t("Обход выключен", "Bypass off"),
    starting: t("Включаем…", "Turning on…"),
    stopping: t("Выключаем…", "Turning off…"),
    error: t("Ошибка запуска", "Startup error"),
  };
  const serviceText = (v: Status["service"]) =>
    ({
      running: t("Работает", "Running"),
      not_installed: t("Не установлен", "Not installed"),
      stopped: t("Остановлен", "Stopped"),
      start_pending: t("Запуск", "Starting"),
      stop_pending: t("Остановка", "Stopping"),
    })[v];
  const enabled = presets.filter((p) => p.enabled || p.builtin),
    fails = checks.some((c) => c.status === "fail");
  const start = () =>
    run(async () => {
      D(false);
      await api.startTests({ kind, strategies: [] });
      T(await api.getTestProgress());
      await refresh();
    });
  const ranking = test.ranking ?? [],
    ordered = [...strategies].sort((a, b) => {
      const rank = (s: Strategy) =>
        ranking.includes(s.id)
          ? ranking.indexOf(s.id)
          : s.recommended && !ranking.length
            ? -1
            : s.id === settings.strategy
              ? 500
              : 999;
      return rank(a) - rank(b);
    });
  return (
    <div className="shell">
      <aside>
        <div className="brand">
          <svg viewBox="0 0 32 32" fill="currentColor">
            <path d="M7 3h23L17 17H7l7-7H2zm18 26H2l13-14h10l-7 7h12z" />
          </svg>
          Zapret
        </div>
        <nav>
          {(Object.keys(pages) as Page[]).map((p) => {
            const Icon = icons[p];
            return (
              <div key={p}>
                {p === "diagnostics" && <h4>{t("Инструменты", "Tools")}</h4>}
                <button
                  disabled={busy}
                  data-page={p}
                  aria-current={p === page ? "page" : undefined}
                  onClick={() => go(p)}
                >
                  <Icon />
                  {title(p)}
                  {p === "diagnostics" && fails && <i className="dot warn" />}
                </button>
              </div>
            );
          })}
        </nav>
        <footer>
          <ShieldCheck />
          {status.isAdmin
            ? t("Администратор", "Administrator")
            : t("Без прав администратора", "Standard user")}
          <small>Zapret v{status.appVersion}</small>
        </footer>
      </aside>
      <main ref={main} className={page}>
        <header>
          <h1>{title(page)}</h1>
          {busy && <LoaderCircle className="spin" />}
          <div className="grow" />
          <span
            className={
              "pill " + (on ? "good" : bypass === "error" ? "bad" : "")
            }
          >
            <i className="dot" />
            {states[bypass]}
          </span>
        </header>
        {toast &&
          createPortal(
            <div className="toast" role="alert">
              {toast}
              <button
                className="icon"
                aria-label={t("Закрыть", "Close")}
                onClick={() => N("")}
              >
                <X />
              </button>
            </div>,
            document.querySelector("dialog[open]") ?? document.body,
          )}
        <fieldset disabled={busy}>
          {pendingRestart && (
            <div className="banner">
              <RefreshCw />
              <span className="grow">
                {t(
                  "Перезапустите обход, чтобы применить изменения",
                  "Restart bypass to apply changes",
                )}
              </span>
              <button
                className="primary"
                disabled={test.running}
                onClick={() => run(async () => S(await api.applyChanges()))}
              >
                {t("Применить", "Apply")}
              </button>
            </div>
          )}
          {test.running && page !== "strategy" && (
            <button className="banner" onClick={() => go("strategy")}>
              <Activity />
              {t("Идёт проверка стратегий", "Testing strategies")}
              <ChevronRight />
            </button>
          )}
          {page === "home" && (
            <>
              {fails && (
                <button
                  className="banner caution"
                  onClick={() => go("diagnostics")}
                >
                  <TriangleAlert />
                  <span className="grow">
                    {t(
                      "Обнаружены проблемы, которые могут мешать обходу",
                      "Some issues may affect your connection",
                    )}
                  </span>
                  {t("Подробнее", "Details")}
                  <ChevronRight />
                </button>
              )}
              <section className={"hero " + bypass}>
                {waves}
                <button
                  id="power"
                  disabled={changing || test.running}
                  aria-label={
                    on ? t("Выключить", "Turn off") : t("Включить", "Turn on")
                  }
                  onClick={() =>
                    on
                      ? run(async () => S(await api.turnOff()))
                      : !selected || selected.parseError
                        ? go("strategy")
                        : run(async () => S(await api.turnOn()))
                  }
                >
                  {changing ? <LoaderCircle className="spin" /> : <Power />}
                </button>
                <h2 aria-live="polite">{states[bypass]}</h2>
                {mac && status.needsInstall && (
                  <small className="install-note">
                    {t(
                      "Для установки движка macOS один раз запросит пароль.",
                      "macOS will ask for your password once to install the engine.",
                    )}
                  </small>
                )}
                {status.error ? (
                  <small className="bad">{status.error}</small>
                ) : (
                  <button className="link" onClick={() => go("strategy")}>
                    {title("strategy")} <b>{label(active, t)}</b>
                    <ChevronRight />
                  </button>
                )}
              </section>
              <div className="summary">
                <button className="card" onClick={() => go("apps")}>
                  <div className="line">
                    <LayoutGrid />
                    {title("apps")}
                    <ArrowUpRight />
                  </div>
                  <div className="line logos">
                    {enabled.slice(0, 5).map((p) => (
                      <Logo key={p.id} {...p} />
                    ))}
                    {enabled.length > 5 && "+" + (enabled.length - 5)}
                  </div>
                </button>
                <button className="card" onClick={() => go("diagnostics")}>
                  <div className="line">
                    <Activity />
                    {t("Состояние системы", "System status")}
                    <ArrowUpRight />
                  </div>
                  <div className="line services">
                    {[
                      [
                        mac ? t("Движок", "Engine") : t("Служба", "Service"),
                        service,
                      ],
                      [
                        mac
                          ? t("Пакетный фильтр", "Packet filter")
                          : "WinDivert",
                        windivert,
                      ],
                    ].map(([name, v]) => (
                      <span
                        key={name}
                        className={"pill " + (v === "running" ? "good" : "")}
                        title={serviceText(v as Status["service"])}
                      >
                        <i className="dot" />
                        {name}
                        <span>
                          {v === "running"
                            ? t("Вкл", "On")
                            : v.endsWith("pending")
                              ? "…"
                              : t("Выкл", "Off")}
                        </span>
                      </span>
                    ))}
                  </div>
                </button>
              </div>
            </>
          )}
          {page === "strategy" && (
            <>
              <section className="panel test">
                <h2>
                  {test.running
                    ? t("Проверяем стратегии…", "Testing strategies…")
                    : t("Подбор стратегии", "Find a strategy")}
                </h2>
                <p>
                  {test.running
                    ? strategies.find((s) => s.id === test.currentStrategyId)
                        ?.label
                    : t(
                        "Проверим доступ к сервисам и предложим лучший вариант для вашей сети.",
                        "Test service access and find the best option for your network.",
                      )}
                </p>
                <div className="line">
                  {test.running ? (
                    <>
                      <progress value={test.results.length} max={test.total} />
                      <button onClick={() => run(() => api.cancelTests())}>
                        {t("Остановить", "Stop")}
                      </button>
                    </>
                  ) : (
                    <>
                      <select
                        aria-label={t("Тип проверки", "Test type")}
                        value={kind}
                        onChange={(e) => K(e.target.value as typeof kind)}
                      >
                        <option value="standard">
                          {t("Доступ к сайтам", "Website access")}
                        </option>
                        <option value="dpi">
                          {t("Проверка DPI", "DPI check")}
                        </option>
                      </select>
                      <button
                        id="test"
                        className="primary"
                        disabled={changing || !strategies.length}
                        onClick={() => (on ? D(true) : start())}
                      >
                        <Activity />
                        {t("Запустить проверку", "Run tests")}
                      </button>
                    </>
                  )}
                </div>
              </section>
              {confirm && (
                <Modal
                  title={t("Начать проверку?", "Start testing?")}
                  t={t}
                  close={() => D(false)}
                >
                  <p>
                    {t(
                      "Текущий обход остановится. Во время проверки связь может прерываться.",
                      "The current bypass will stop. Your connection may be interrupted during testing.",
                    )}
                  </p>
                  <button className="primary" onClick={start}>
                    {t("Начать", "Start")}
                  </button>
                </Modal>
              )}
              <h3>{t("Стратегии", "Strategies")}</h3>
              <section className="panel">
                {!ordered.length && (
                  <p className="row">
                    {t(
                      "Стратегии не найдены. Проверьте папку Zapret.",
                      "No strategies found. Check your Zapret folder.",
                    )}
                  </p>
                )}
                {ordered.map((s) => {
                  const r =
                      test.results.find((r) => r.strategyId === s.id) ??
                      (!test.running ? s.lastTest : null),
                    chosen = s.id === settings.strategy;
                  return (
                    <div className="row strategyRow" key={s.id}>
                      <div className="grow">
                        <div className="line wrap">
                          <strong>{label(s, t)}</strong>
                          {!test.running &&
                            (ranking[0] === s.id ||
                              (!ranking.length && s.recommended)) && (
                              <span className="pill good">
                                {t("Рекомендуем", "Recommended")}
                              </span>
                            )}
                          {r && (
                            <small
                              className={
                                r.verdict === "works"
                                  ? "good"
                                  : r.verdict === "partial"
                                    ? "warn"
                                    : "bad"
                              }
                            >
                              {
                                {
                                  works: t("Работает", "Works"),
                                  partial: t(
                                    "Работает частично",
                                    "Partly works",
                                  ),
                                  fails: t("Не работает", "Doesn’t work"),
                                  did_not_start: t(
                                    "Не запустилась",
                                    "Did not start",
                                  ),
                                }[r.verdict]
                              }
                            </small>
                          )}
                        </div>
                        {s.parseError && (
                          <small className="bad">{s.parseError}</small>
                        )}
                        {r && (
                          <div className="line wrap results">
                            {r.services.map((v) => (
                              <span
                                key={v.name}
                                aria-label={v.name + " " + v.result}
                              >
                                <Result value={v.result} />
                                {v.name}
                              </span>
                            ))}
                          </div>
                        )}
                      </div>
                      {chosen ? (
                        <span className="line good">
                          <Check />
                          {t("Выбрана", "Selected")}
                        </span>
                      ) : (
                        <button
                          disabled={!!s.parseError || test.running || changing}
                          onClick={() => save({ strategy: s.id })}
                        >
                          {t("Выбрать", "Use this strategy")}
                        </button>
                      )}
                    </div>
                  );
                })}
              </section>
            </>
          )}
          {page === "apps" && (
            <Apps
              {...{ t, run, presets, entries, refresh, mac }}
              update={(p, u) => {
                P(p);
                U(u);
              }}
              setEntries={E}
            />
          )}
          {page === "settings" && (
            <Preferences
              {...{ t, settings, save, run, refresh, mac }}
              canRemove={!status.needsInstall && !test.running && !changing}
              onRemoved={S}
            />
          )}
          {["diagnostics", "updates", "logs"].includes(page) && (
            <Tools
              {...{ page, t, run, checks, status, refresh }}
              setChecks={C}
            />
          )}
        </fieldset>
      </main>
    </div>
  );
}
