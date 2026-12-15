import { useEffect, useState } from "react";
import { RefreshCw, FolderOpen } from "lucide-react";
import {
  api,
  events,
  type DiagnosticCheck,
  type Status,
  type LogLine,
  type UpdateInfo,
  type HostsInfo,
} from "./api";
import { Modal, Row, Result, type T, type Run, type Page } from "./ui";
export default function Tools({
  page,
  t,
  run,
  checks,
  setChecks,
  status,
  refresh,
}: {
  page: Page;
  t: T;
  run: Run;
  checks: DiagnosticCheck[];
  setChecks: (c: DiagnosticCheck[]) => void;
  status: Status;
  refresh: () => Promise<void>;
}) {
  const [confirm, D] = useState<{
      text: string;
      action: () => Promise<void>;
    }>(),
    [logs, L] = useState<LogLine[]>([]),
    [update, U] = useState<UpdateInfo>(),
    [hosts, H] = useState<HostsInfo>(),
    [result, R] = useState("");
  const done = t("Готово", "Done"),
    check = t("Проверить", "Check");
  useEffect(() => {
    if (page !== "logs") return;
    void run(async () => L(await api.getLogs()));
    return events.on("log", (v) => L((lines) => [...lines, v]));
  }, [page]);
  const modal = confirm && (
    <Modal
      title={t("Подтвердите действие", "Confirm action")}
      close={() => D(undefined)}
      t={t}
    >
      <p>{confirm.text}</p>
      <button
        className="primary"
        onClick={() =>
          run(async () => {
            D(undefined);
            await confirm.action();
            await refresh();
          }, done)
        }
      >
        {t("Продолжить", "Continue")}
      </button>
    </Modal>
  );
  if (page === "diagnostics")
    return (
      <>
        {modal}
        <div className="line">
          <button
            className="primary"
            onClick={() =>
              run(async () => setChecks(await api.runDiagnostics()), done)
            }
          >
            <RefreshCw />
            {t("Проверить снова", "Run again")}
          </button>
        </div>
        <h3>{t("Проверка системы", "System checks")}</h3>
        <section className="panel">
          {!checks.length && <Row title={t("Нет результатов", "No results")} />}
          {checks.map((c) => (
            <div className="row" key={c.id}>
              <Result value={c.status} />
              <div className="grow">
                <strong>{c.title}</strong>
                <small>{c.detail}</small>
              </div>
              {c.link && (
                <button onClick={() => run(() => api.openExternal(c.link!))}>
                  {t("Подробнее", "Details")}
                </button>
              )}
              {c.fixId && (
                <button
                  onClick={() =>
                    D({
                      text: [
                        c.title,
                        c.detail,
                        status.platform === "macos"
                          ? t(
                              "Движок попробует устранить обнаруженные проблемы на этом Mac.",
                              "The engine will try to repair the issues found on this Mac.",
                            )
                          : t(
                              "Исправление может изменить настройки Windows или удалить конфликтующие службы.",
                              "This fix may change Windows settings or remove conflicting services.",
                            ),
                      ]
                        .filter(Boolean)
                        .join(" · "),
                      action: async () =>
                        setChecks(await api.applyFix(c.fixId!)),
                    })
                  }
                >
                  {c.fixId === "repair"
                    ? t("Исправить", "Repair")
                    : c.fixLabel || t("Исправить", "Fix")}
                </button>
              )}
            </div>
          ))}
        </section>
        <h3>Discord</h3>
        <section className="panel">
          <Row title={t("Кэш Discord", "Discord cache")} hint={result}>
            <button
              onClick={() =>
                D({
                  text: t(
                    "Закрыть Discord и очистить локальный кэш?",
                    "Close Discord and clear its local cache?",
                  ),
                  action: async () => {
                    R((await api.clearDiscordCache()).join(" "));
                    setChecks(await api.runDiagnostics());
                  },
                })
              }
            >
              {t("Очистить", "Clear")}
            </button>
          </Row>
        </section>
      </>
    );
  if (page === "updates")
    return (
      <>
        {modal}
        <section className="panel">
          <Row
            title={
              t("Версия приложения", "App version") +
              " · " +
              (update?.current ?? status.appVersion)
            }
            hint={
              update?.error ??
              (update?.hasUpdate
                ? t("Доступна версия ", "Version available · ") + update.latest
                : update
                  ? t("Установлена последняя версия", "Up to date")
                  : undefined)
            }
          >
            {update?.hasUpdate && (
              <button
                className="primary"
                onClick={() => run(() => api.openExternal(update.releaseUrl))}
              >
                {t("Открыть релиз", "Open release")}
              </button>
            )}
            <button
              onClick={() =>
                run(async () => {
                  const v = await api.checkUpdates();
                  U(v);
                  if (v.error) throw Error(v.error);
                })
              }
            >
              {check}
            </button>
          </Row>
          <Row
            title={t("Список IP", "IP list")}
            hint={t(
              "Загрузить свежие диапазоны адресов",
              "Download the latest address ranges",
            )}
          >
            <button
              onClick={() =>
                D({
                  text: t(
                    "Обновить локальный список IP?",
                    "Update your local IP list?",
                  ),
                  action: () => api.updateIpsetList(),
                })
              }
            >
              {t("Обновить", "Update")}
            </button>
          </Row>
          <Row
            title={t("Файл hosts", "Hosts file")}
            hint={
              hosts?.error ??
              (hosts?.upToDate
                ? t("Изменения не нужны", "Up to date")
                : hosts
                  ? t("Есть новые записи", "New entries available")
                  : undefined)
            }
          >
            {hosts && !hosts.upToDate && !hosts.error && (
              <button
                className="primary"
                onClick={() =>
                  D({
                    text:
                      t(
                        "Добавить записи в системный файл hosts? Сначала будет создана резервная копия.",
                        "Update the system hosts file? A backup will be created first.",
                      ) +
                      " " +
                      hosts.missingLines.join(" · "),
                    action: async () => {
                      const v = await api.applyHosts();
                      H(v);
                      if (v.error) throw Error(v.error);
                    },
                  })
                }
              >
                {t("Применить", "Apply")}
              </button>
            )}
            <button
              onClick={() =>
                run(async () => {
                  const v = await api.checkHosts();
                  H(v);
                  if (v.error) throw Error(v.error);
                })
              }
            >
              {check}
            </button>
          </Row>
        </section>
        <small className="engine-version">
          {t("Версия движка", "Engine version")} · {status.zapretVersion}
        </small>
      </>
    );
  return (
    <>
      <div className="line">
        {(["root", "lists", "results"] as const).map((which, i) => (
          <button key={which} onClick={() => run(() => api.openFolder(which))}>
            <FolderOpen />
            {
              [
                t("Папка Zapret", "Zapret folder"),
                t("Списки", "Lists"),
                t("Результаты", "Results"),
              ][i]
            }
          </button>
        ))}
      </div>
      <h3>{t("События", "Events")}</h3>
      <section className="panel">
        {!logs.length && <Row title={t("Пока нет событий", "No events yet")} />}
        {[...logs].reverse().map((l, i) => (
          <div className="log" key={i}>
            <time>{new Date(l.ts).toLocaleTimeString()}</time>
            <b className={l.level === "error" ? "bad" : l.level}>{l.level}</b>
            <span>{l.source}</span>
            {l.text}
          </div>
        ))}
      </section>
    </>
  );
}
