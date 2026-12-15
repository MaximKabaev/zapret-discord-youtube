import { useEffect, useState } from "react";
import {
  Plus,
  ScanLine,
  Trash2,
  ChevronRight,
  Search,
  Info,
} from "lucide-react";
import {
  api,
  events,
  type Preset,
  type Settings,
  type CustomEntries,
  type ParsedEntry,
  type LearnProgress,
  type RunningProcess,
} from "./api";
import { Row, Modal, Logo, Toggle, type Run, type T } from "./ui";
type List = "bypass" | "exclude";
export default function Apps({
  t,
  run,
  presets,
  mac,
  entries,
  refresh,
  update,
  setEntries,
}: {
  t: T;
  run: Run;
  presets: Preset[];
  mac: boolean;
  entries: CustomEntries;
  refresh: () => Promise<void>;
  update: (p: Preset[], s: Settings) => void;
  setEntries: (e: CustomEntries) => void;
}) {
  const [search, setSearch] = useState(""),
    [dialog, show] = useState<"add" | "learn" | Preset>(),
    [raw, R] = useState(""),
    [parsed, V] = useState<ParsedEntry[]>([]),
    [selected, S] = useState<string[]>([]),
    [list, L] = useState<List>("bypass"),
    [procs, P] = useState<RunningProcess[]>([]),
    [pid, I] = useState(0),
    [seconds, D] = useState(10),
    [learn, W] = useState<LearnProgress>(),
    [remove, M] = useState<{ value: string; list: List }>();
  useEffect(() => events.on("learn-progress", W), []);
  const close = () => {
    show(undefined);
    R("");
    V([]);
    S([]);
    L("bypass");
    M(undefined);
  };
  const enable = (p: Preset) =>
    run(async () => {
      const result = await api.setPresetEnabled(p.id, !p.enabled);
      update(result.presets, result.settings);
      close();
      await refresh();
    });
  const openLearn = () =>
    run(async () => {
      const [ps, progress] = await Promise.all([
        api.listProcesses(),
        api.getLearnProgress(),
      ]);
      P(ps);
      I(ps[0]?.pid ?? 0);
      W(progress.running || progress.processName ? progress : undefined);
      show("learn");
    });
  const add = () =>
    run(
      async () => {
        setEntries(await api.addEntries(selected, list));
        close();
        await refresh();
      },
      t("Адреса добавлены", "Addresses added"),
    );
  const p = typeof dialog === "object" ? dialog : null,
    requirements = p?.requires;
  const choices =
    dialog === "learn" && learn ? [...learn.domains, ...learn.ips] : parsed;
  const addLabel = t("Добавить адрес", "Add address"),
    learnLabel = t("Из приложения", "Learn from app");
  const listName = (l: List) =>
    l === "bypass" ? t("Обход", "Bypass") : t("Исключения", "Exclusions");
  const query = search.trim().toLowerCase();
  const matches = presets.filter(
    (p) =>
      p.name.toLowerCase().includes(query) ||
      p.domains.some((domain) => domain.toLowerCase().includes(query)) ||
      (p.builtin && (p.id + ".com").includes(query)),
  );
  const groups = [
    { title: t("Сервисы", "Services"), categories: ["media", "web", "dev"] },
    {
      title: t("Соцсети и мессенджеры", "Social & messaging"),
      categories: ["chat"],
    },
    { title: t("Игры", "Games"), categories: ["game"] },
  ];
  const placeholder = t(
    "Поиск по названию или домену",
    "Search by name or domain",
  );
  const confidenceHint = t(
    "Результат зависит от провайдера. Если он блокирует IP-адреса, обход может не помочь.",
    "Results depend on your provider. Bypass may not help if IP addresses are blocked.",
  );
  return (
    <>
      <div className="line apps-toolbar">
        <label className="grow search">
          <Search aria-hidden />
          <input
            type="search"
            aria-label={placeholder}
            placeholder={placeholder}
            value={search}
            onChange={(event) => {
              setSearch(event.target.value);
              event.currentTarget.closest("main")?.scrollTo(0, 0);
            }}
          />
        </label>
        <button id="add" className="primary" onClick={() => show("add")}>
          <Plus />
          {addLabel}
        </button>
        <button id="learn" onClick={openLearn}>
          <ScanLine />
          {learnLabel}
        </button>
      </div>
      {!matches.length && (
        <p className="empty-search" role="status">
          {t(
            "Ничего не найдено. Попробуйте другое название или домен.",
            "No matches. Try another name or domain.",
          )}
        </p>
      )}
      {groups.map(({ title, categories }) => {
        const items = matches.filter((p) => categories.includes(p.category));
        if (!items.length) return null;
        return (
          <section key={title}>
            <h3>
              {title} <span className="group-count">{items.length}</span>
            </h3>
            <div className="grid">
              {items.map((p) => (
                <div className="panel preset" key={p.id}>
                  <button className="link grow" onClick={() => show(p)}>
                    <Logo {...p} />
                    <span className="preset-name">
                      <strong>{p.name}</strong>
                      {p.confidence === "best-effort" && (
                        <small title={confidenceHint} className="confidence">
                          <Info aria-hidden />
                          {t("Может не сработать", "May not work")}
                        </small>
                      )}
                    </span>
                    <ChevronRight />
                  </button>
                  {p.builtin ? (
                    <small>{t("Встроено", "Built in")}</small>
                  ) : (
                    <Toggle
                      name={p.name}
                      on={p.enabled}
                      set={() =>
                        !p.enabled &&
                        (p.category === "game" ||
                          p.requires.ipset ||
                          p.unexclude.length)
                          ? show(p)
                          : enable(p)
                      }
                    />
                  )}
                </div>
              ))}
            </div>
          </section>
        );
      })}
      <h3>{t("Мои адреса", "My addresses")}</h3>
      <section className="panel">
        {!Object.values(entries).some((v) => v.length) && (
          <Row
            title={t("Список пуст", "No addresses yet")}
            hint={t(
              "Добавьте ссылку, домен или IP вручную либо выберите запущенное приложение.",
              "Paste a link, domain or IP, or learn from a running app.",
            )}
          />
        )}
        {(["bypass", "exclude"] as const).map((list) =>
          (list === "bypass"
            ? [...entries.domains, ...entries.ips]
            : [...entries.excludedDomains, ...entries.excludedIps]
          ).map((value) => (
            <Row key={list + value} title={value}>
              <small>{listName(list)}</small>
              <button
                className="icon"
                aria-label={t("Удалить ", "Remove ") + value}
                onClick={() => M({ value, list })}
              >
                <Trash2 />
              </button>
            </Row>
          )),
        )}
      </section>
      {remove && (
        <Modal
          title={t("Удалить адрес?", "Remove address?")}
          t={t}
          close={close}
        >
          <p>{remove.value}</p>
          <button
            onClick={() =>
              run(async () => {
                setEntries(await api.removeEntry(remove.value, remove.list));
                close();
                await refresh();
              })
            }
          >
            {t("Удалить", "Remove")}
          </button>
        </Modal>
      )}
      {p && (
        <Modal title={p.name} t={t} close={close}>
          <p>{t(p.descriptionRu ?? p.description, p.description)}</p>
          {p.confidence === "best-effort" && (
            <small className="confidence">
              <Info aria-hidden />
              {confidenceHint}
            </small>
          )}
          {!p.enabled && requirements?.ipset && !requirements.gameFilter && (
            <p>
              {t(
                "Будет включён полный список IP.",
                "This will enable the full IP list.",
              )}
            </p>
          )}
          {requirements?.gameFilter && !p.enabled && (
            <p>
              {t(
                "Для игры включим игровой фильтр",
                "This game will enable the game filter",
              )}{" "}
              (
              {requirements.gameFilter === "all"
                ? "TCP + UDP"
                : requirements.gameFilter.toUpperCase()}
              )
              {requirements.ipset &&
                t(", полный список IP", ", the full IP list")}
              {requirements.udpAnyIp &&
                t(
                  " и игровой UDP для любых серверов",
                  " and game UDP for any server",
                )}
              .
            </p>
          )}
          {!p.enabled && p.unexclude.length > 0 && (
            <p>
              {t("Уберём из исключений", "Domains removed from exclusions")} ·{" "}
              {p.unexclude.join(", ")}
            </p>
          )}
          {p.tips.map((tip, i) => {
            // The second WARDOGS tip refers to the Windows-only fake packet setting.
            if (mac && p.id === "wardogs" && i === 1) return null;
            return <p key={tip}>{t(p.tipsRu[i] ?? tip, tip)}</p>;
          })}
          {p.builtin && (
            <p>
              {t(
                "Входит в базовый список и всегда доступно при включённом обходе.",
                "Always included when bypass is on.",
              )}
            </p>
          )}
          {!!(p.domains.length + p.ipRanges.length) && (
            <details>
              <summary>{t("Домены и сети", "Domains and networks")}</summary>
              <p>{[...p.domains, ...p.ipRanges].join(", ")}</p>
            </details>
          )}
          {!p.builtin && (
            <button className="primary" onClick={() => enable(p)}>
              {p.enabled ? t("Отключить", "Disable") : t("Включить", "Enable")}
            </button>
          )}
        </Modal>
      )}
      {(dialog === "add" || dialog === "learn") && (
        <Modal
          title={dialog === "add" ? addLabel : learnLabel}
          t={t}
          close={close}
        >
          {dialog === "add" ? (
            <>
              <p>
                {t(
                  "Вставьте ссылки, домены или IP через пробел или с новой строки.",
                  "Enter links, domains or IPs separated by spaces or new lines.",
                )}
              </p>
              <textarea
                aria-label={addLabel}
                placeholder="https://example.com/page"
                value={raw}
                onChange={(e) => {
                  R(e.target.value);
                  V([]);
                  S([]);
                }}
              />
              <select
                value={list}
                aria-label={t("Список", "List")}
                onChange={(e) => {
                  L(e.target.value as List);
                  S([]);
                  V([]);
                }}
              >
                <option value="bypass">{listName("bypass")}</option>
                <option value="exclude">{listName("exclude")}</option>
              </select>
              {!parsed.length && (
                <button
                  className="primary"
                  disabled={!raw.trim()}
                  onClick={() =>
                    run(async () => {
                      const values = await api.parseEntries(raw);
                      V(values);
                      S([
                        ...new Set(
                          values.flatMap((v) =>
                            v.value && (!v.alreadyCovered || list === "exclude")
                              ? [v.value]
                              : [],
                          ),
                        ),
                      ]);
                      if (!values.length)
                        throw Error(
                          t("Адреса не найдены", "No addresses found"),
                        );
                    })
                  }
                >
                  {t("Проверить", "Review")}
                </button>
              )}
            </>
          ) : !learn ? (
            <>
              <p>
                {mac
                  ? t(
                      "Выберите процесс и пользуйтесь приложением. На Mac можно собрать только IP-адреса.",
                      "Choose a process and use the app. On Mac, only IP addresses can be collected.",
                    )
                  : t(
                      "Выберите процесс и пользуйтесь приложением, пока мы собираем адреса его подключений.",
                      "Choose a process and use the app while we collect connection addresses.",
                    )}
              </p>
              <select
                aria-label={t("Процесс", "Process")}
                value={pid}
                onChange={(e) => I(+e.target.value)}
              >
                {procs.map((p) => (
                  <option key={p.pid} value={p.pid}>
                    {p.name} · {p.pid} {p.title}
                  </option>
                ))}
              </select>
              {!procs.length && (
                <small>
                  {t("Нет доступных процессов", "No processes available")}
                </small>
              )}
              <div className="line">
                <select
                  aria-label={t("Длительность", "Duration")}
                  value={seconds}
                  onChange={(e) => D(+e.target.value)}
                >
                  {[5, 10, 30, 60].map((n) => (
                    <option key={n} value={n}>
                      {n} {t("сек.", "sec")}
                    </option>
                  ))}
                </select>
                <button
                  disabled={!pid}
                  className="primary"
                  onClick={() =>
                    run(async () => {
                      await api.startLearn(pid, seconds);
                      W(await api.getLearnProgress());
                    })
                  }
                >
                  {t("Начать", "Start")}
                </button>
              </div>
            </>
          ) : (
            <>
              <strong>
                {learn.processName} ·{" "}
                {learn.running
                  ? learn.secondsLeft + t(" сек.", " sec")
                  : t("Сбор завершён", "Finished")}
              </strong>
              {learn.error && <p className="bad">{learn.error}</p>}
              {learn.running ? (
                <button onClick={() => run(() => api.stopLearn())}>
                  {t("Остановить", "Stop")}
                </button>
              ) : (
                <button
                  onClick={() => {
                    W(undefined);
                    S([]);
                  }}
                >
                  {t("Собрать заново", "Start over")}
                </button>
              )}
              {!learn.running && !choices.length && (
                <small>{t("Адреса не найдены", "No addresses found")}</small>
              )}
            </>
          )}
          {choices.map((v, i) => {
            const value = v.value,
              covered = v.alreadyCovered && list === "bypass";
            return (
              <label className="line choice" key={i}>
                {value ? (
                  <>
                    <input
                      type="checkbox"
                      disabled={covered}
                      checked={selected.includes(value)}
                      onChange={() =>
                        S(
                          selected.includes(value)
                            ? selected.filter((x) => x !== value)
                            : [...selected, value],
                        )
                      }
                    />
                    {value}
                    {covered && (
                      <small>{t("Уже в списке", "Already covered")}</small>
                    )}
                  </>
                ) : (
                  <span className="bad">
                    {t("Неверный адрес", "Invalid address")} ·{" "}
                    {"input" in v && v.input}
                  </span>
                )}
              </label>
            );
          })}
          {!!choices.length && (
            <button
              className="primary"
              disabled={
                !selected.length || (dialog === "learn" && learn?.running)
              }
              onClick={add}
            >
              {t("Добавить выбранные", "Add selected")}
            </button>
          )}
        </Modal>
      )}
    </>
  );
}
