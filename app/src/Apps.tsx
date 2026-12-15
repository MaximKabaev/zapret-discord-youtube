import { useEffect, useState } from "react";
import { Plus, ScanLine, Trash2, ChevronRight } from "lucide-react";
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
const tips: Record<string, string[]> = {
  cs2: [
    "При каждом запуске обхода список адресов серверов обновляется из данных Valve.",
  ],
  pubg: [
    "Если связь в матчах обрывается, включите в настройках «Игровой UDP для любых серверов».",
  ],
  wardogs: [
    "По опыту игроков лучше всего работает ALT 11.",
    "Если вход зависает, проверьте домены игры. Если при подключении к матчу вас возвращает в меню, попробуйте FAKE TLS AUTO или смените имитацию игрового UDP в настройках.",
    "Обработка UDP для любых серверов может мешать звонкам, торрентам и VPN.",
  ],
};
type List = "bypass" | "exclude";
export default function Apps({
  t,
  run,
  presets,
  entries,
  refresh,
  update,
  setEntries,
}: {
  t: T;
  run: Run;
  presets: Preset[];
  entries: CustomEntries;
  refresh: () => Promise<void>;
  update: (p: Preset[], s: Settings) => void;
  setEntries: (e: CustomEntries) => void;
}) {
  const [dialog, show] = useState<"add" | "learn" | Preset>(),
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
    game = p?.category === "game",
    requirements = p?.requires;
  const choices =
    dialog === "learn" && learn ? [...learn.domains, ...learn.ips] : parsed;
  const addLabel = t("Добавить адрес", "Add address"),
    learnLabel = t("Из приложения", "Learn from app");
  const listName = (l: List) =>
    l === "bypass" ? t("Обход", "Bypass") : t("Исключения", "Exclusions");
  return (
    <>
      <div className="line">
        <button id="add" className="primary" onClick={() => show("add")}>
          <Plus />
          {addLabel}
        </button>
        <button id="learn" onClick={openLearn}>
          <ScanLine />
          {learnLabel}
        </button>
      </div>
      {(["web", "game"] as const).map((group) => (
        <div key={group}>
          <h3>
            {group === "game" ? t("Игры", "Games") : t("Сервисы", "Services")}
          </h3>
          <div className="grid">
            {presets
              .filter((p) => (p.category === "game") === (group === "game"))
              .map((p) => (
                <div className="panel preset" key={p.id}>
                  <button className="link grow" onClick={() => show(p)}>
                    <Logo {...p} />
                    <strong>{p.name}</strong>
                    <ChevronRight />
                  </button>
                  {p.builtin ? (
                    <small>{t("Встроено", "Built in")}</small>
                  ) : (
                    <Toggle
                      name={p.name}
                      on={p.enabled}
                      set={() =>
                        p.category === "game" && !p.enabled
                          ? show(p)
                          : enable(p)
                      }
                    />
                  )}
                </div>
              ))}
          </div>
        </div>
      ))}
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
          {game && !p.enabled && (
            <p>
              {t(
                "Для игры включим игровой фильтр",
                "This game will enable the game filter",
              )}{" "}
              (
              {requirements?.gameFilter === "all"
                ? "TCP + UDP"
                : requirements?.gameFilter?.toUpperCase()}
              )
              {requirements?.ipset &&
                t(", полный список IP", ", the full IP list")}
              {requirements?.udpAnyIp &&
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
          {p.tips.map((tip, i) => (
            <p key={tip}>{t(tips[p.id]?.[i] ?? tip, tip)}</p>
          ))}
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
                {t(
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
