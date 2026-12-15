import { useState } from "react";
import {
  api,
  type Settings,
  type SettingsPatch,
  type FakesInfo,
  type Status,
} from "./api";
import { Row, Toggle, Modal, type Run, type T } from "./ui";
export default function Preferences({
  t,
  settings: s,
  mac,
  canRemove,
  onRemoved,
  save,
  run,
  refresh,
}: {
  t: T;
  settings: Settings;
  mac: boolean;
  canRemove: boolean;
  onRemoved: (status: Status) => void;
  save: (patch: SettingsPatch) => void;
  run: Run;
  refresh: () => Promise<void>;
}) {
  const [removing, setRemoving] = useState(false),
    [fakes, F] = useState<FakesInfo>(),
    [fake, H] = useState<{ key: "discordUdp" | "gameUdp"; name: string }>();
  const g = s.gameFilter,
    a = s.app,
    off = t("Отключено", "Off");
  function select<V extends string>(
    name: string,
    value: V,
    options: Record<V, string>,
    set: (v: V) => void,
    hint?: string,
  ) {
    return (
      <Row title={name} hint={hint}>
        <select
          aria-label={name}
          value={value}
          onChange={(e) => set(e.target.value as V)}
        >
          {(Object.keys(options) as V[]).map((v) => (
            <option key={v} value={v}>
              {options[v]}
            </option>
          ))}
        </select>
      </Row>
    );
  }
  function toggle(
    name: string,
    value: boolean,
    set: (v: boolean) => void,
    hint?: string,
  ) {
    return (
      <Row title={name} hint={hint}>
        <Toggle name={name} on={value} set={() => set(!value)} />
      </Row>
    );
  }
  return (
    <>
      <h3>{t("Приложение", "Application")}</h3>
      <section className="panel">
        {select(
          t("Язык", "Language"),
          a.language,
          { ru: "Русский", en: "English" },
          (language) => save({ app: { language } }),
        )}
        {select(
          t("Тема", "Theme"),
          a.theme,
          {
            system: t("Системная", "System"),
            dark: t("Тёмная", "Dark"),
            light: t("Светлая", "Light"),
          },
          (theme) => save({ app: { theme } }),
        )}
        {toggle(
          mac
            ? t(
                "Оставлять в строке меню при закрытии",
                "Keep in menu bar on close",
              )
            : t("Сворачивать в трей при закрытии", "Minimize to tray on close"),
          a.closeToTray,
          (closeToTray) => save({ app: { closeToTray } }),
        )}
        {toggle(
          t(
            mac
              ? "Запускать при входе в систему"
              : "Запускать при входе в Windows",
            "Launch at login",
          ),
          a.launchAtLogin,
          (launchAtLogin) => save({ app: { launchAtLogin } }),
        )}
        {toggle(
          t(
            "Проверять обновления автоматически",
            "Automatically check for updates",
          ),
          s.autoUpdateCheck,
          (autoUpdateCheck) => save({ autoUpdateCheck }),
        )}
      </section>
      <h3>{t("Игровой фильтр", "Game filter")}</h3>
      <section className="panel">
        {select(
          t("Протоколы", "Protocols"),
          g.mode,
          { disabled: off, all: "TCP + UDP", tcp: "TCP", udp: "UDP" },
          (mode) => save({ gameFilter: { mode } }),
        )}
        {(["tcpPorts", "udpPorts"] as const).map((key) => (
          <Row
            key={key}
            title={t("Порты ", "Ports · ") + key.slice(0, 3).toUpperCase()}
          >
            <form
              key={g[key]}
              onSubmit={(e) => {
                e.preventDefault();
                const value = String(
                  new FormData(e.currentTarget).get("ports"),
                );
                const input = e.currentTarget.elements.namedItem(
                  "ports",
                ) as HTMLInputElement;
                if (
                  value.split(",").some((range) => {
                    const [from, to = from] = range.split("-").map(Number);
                    return from < 1 || to > 65535 || from > to;
                  })
                ) {
                  input.setCustomValidity(
                    t(
                      "Укажите порты от 1 до 65535 в порядке возрастания.",
                      "Enter ascending ranges from 1 to 65535.",
                    ),
                  );
                  input.reportValidity();
                  return;
                }
                save({ gameFilter: { [key]: value } });
              }}
            >
              <input
                onInput={(e) => e.currentTarget.setCustomValidity("")}
                required
                name="ports"
                pattern="[0-9]+(-[0-9]+)?(,[0-9]+(-[0-9]+)?)*"
                aria-label={key}
                defaultValue={g[key]}
              />
              <button>{t("Сохранить", "Save")}</button>
            </form>
          </Row>
        ))}
        {toggle(
          t("Игровой UDP для любых серверов", "Game UDP to any server"),
          g.udpAnyIp,
          (udpAnyIp) => save({ gameFilter: { udpAnyIp } }),
          t(
            "Для игр на облачных серверах с меняющимися IP. Может мешать звонкам, торрентам и VPN по UDP.",
            "Helps games on cloud servers with changing IPs. May disrupt calls, torrents and UDP VPNs.",
          ),
        )}
      </section>
      <h3>{t("Фильтрация", "Filtering")}</h3>
      <section className="panel">
        {select(
          t("Фильтр IPSet", "IPSet filter"),
          s.ipset,
          {
            none: t("Без списка", "None"),
            loaded: t("Полный список", "Loaded list"),
            any: t("Любой IP", "Any IP"),
          },
          (ipset) => save({ ipset }),
          {
            none: t(
              "Обход по списку IP отключён. Правила для доменов остаются.",
              "Skip IP list rules. Domain rules still apply.",
            ),
            loaded: t(
              "Применять правила IP только к адресам из загруженного списка.",
              "Apply IP rules only to addresses on the downloaded list.",
            ),
            any: t(
              "Применять правила ко всем IP, кроме исключений.",
              "Apply rules to every IP except exclusions.",
            ),
          }[s.ipset],
        )}
        {!mac &&
          select(
            "YouTube WebSocket",
            s.youtubeWs,
            {
              disabled: off,
              "ws-fake": "WS Fake",
              "ws-disorder": "WS Disorder",
              "ws-disorder2": "WS Disorder 2",
            },
            (youtubeWs) => save({ youtubeWs }),
          )}
      </section>
      <h3>{t("Дополнительно", "Advanced")}</h3>
      <section className="panel">
        {mac ? (
          <Row
            title={t(
              "Удалить сетевой движок с этого Mac",
              "Remove the network engine from this Mac",
            )}
          >
            <button
              className="bad"
              disabled={!canRemove}
              onClick={() => setRemoving(true)}
            >
              {t("Удалить…", "Remove…")}
            </button>
          </Row>
        ) : (
          <>
            <Row
              title={t("Имитация пакетов UDP", "UDP fake packets")}
              hint={t(
                "Замена активных файлов .bin",
                "Replace active .bin files",
              )}
            >
              <button onClick={() => run(async () => F(await api.getFakes()))}>
                {t("Настроить", "Configure")}
              </button>
            </Row>
            {fakes &&
              (["discordUdp", "gameUdp"] as const).map((key) => (
                <Row
                  key={key}
                  title={
                    key === "discordUdp"
                      ? "Discord UDP"
                      : t("Игровой UDP", "Game UDP")
                  }
                >
                  <select
                    aria-label={key}
                    value={fakes[key] ?? ""}
                    onChange={(e) => H({ key, name: e.target.value })}
                  >
                    <option disabled value="">
                      —
                    </option>
                    {fakes.options.map((o) => (
                      <option key={o}>{o}</option>
                    ))}
                  </select>
                </Row>
              ))}
          </>
        )}
      </section>
      {removing && (
        <Modal
          t={t}
          title={t("Удалить сетевой движок?", "Remove the network engine?")}
          close={() => setRemoving(false)}
        >
          <p>
            {t(
              "Обход отключится. macOS запросит пароль для удаления движка. При следующем включении Zapret установит его снова.",
              "Bypass will turn off. macOS will ask for your password to remove the engine. Zapret will reinstall it the next time you turn on bypass.",
            )}
          </p>
          <div className="line confirm-actions">
            <button onClick={() => setRemoving(false)}>
              {t("Отмена", "Cancel")}
            </button>
            <button
              className="bad"
              disabled={!canRemove}
              onClick={() =>
                run(
                  async () => {
                    setRemoving(false);
                    onRemoved(await api.uninstallEngine());
                  },
                  t("Движок удалён", "Engine removed"),
                )
              }
            >
              {t("Удалить движок", "Remove engine")}
            </button>
          </div>
        </Modal>
      )}
      {fake && (
        <Modal
          t={t}
          title={t("Заменить активный файл?", "Replace active file?")}
          close={() => H(undefined)}
        >
          <p>{fake.name}.bin</p>
          <button
            onClick={() =>
              run(async () => {
                F(await api.setFake(fake.key, fake.name));
                H(undefined);
                await refresh();
              })
            }
          >
            {t("Заменить", "Replace")}
          </button>
        </Modal>
      )}
    </>
  );
}
