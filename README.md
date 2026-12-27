<div align="center">

<img src="app/src-tauri/icons/128x128.png" width="96" alt="Zapret" />

# Zapret App

**A desktop app for [zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube): one button instead of `service.bat` menus**
<br/>
**Десктопное приложение для [zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube): одна кнопка вместо меню `service.bat`**

[![Download](https://img.shields.io/github/v/release/MaximKabaev/zapret-discord-youtube?label=Download&style=for-the-badge&color=5ee6c4&logo=windows)](https://github.com/MaximKabaev/zapret-discord-youtube/releases/latest)
&nbsp;
![Windows 10/11](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-2b2f36?style=for-the-badge&logo=windows)
&nbsp;
![macOS 13+](https://img.shields.io/badge/macOS-13%2B%20Apple%20Silicon-2b2f36?style=for-the-badge&logo=apple)
&nbsp;
![zapret2](https://img.shields.io/badge/engine-zapret2%202.0.0-2b2f36?style=for-the-badge)

[English](#english) · [Русский](#русский)

<img src="docs/screenshots/en-home.png" width="820" alt="Zapret App: home screen" />

</div>

---

## English

Zapret App is a desktop app for **Windows and macOS** built on top of Flowseal's zapret-discord-youtube (zapret2 / winws2 by [bol-van](https://github.com/bol-van/zapret2); on macOS, [zapret-for-mac](https://github.com/naladwepo/zapret-for-mac)). It does everything `service.bat` does, but with a modern UI: you pick a strategy once, and turning the bypass on or off is a single click.

On Windows, the original `.bat` files are still included and work as before. The app and `service.bat` use the same Windows service, so you can switch between them.

### Download and run on Windows

1. Download **`Zapret-App-x.y.z-windows.zip`** from the [latest release](https://github.com/MaximKabaev/zapret-discord-youtube/releases/latest). It has everything: the app, winws2, WinDivert, lists and strategies.
2. Unpack it to a folder **without Cyrillic or special characters** in the path, e.g. `C:\Zapret`.
3. Run **`zapret.exe`** and accept the administrator prompt.
4. Press the big power button. Done: the bypass runs as a Windows service and starts with Windows.

To turn it off, press the button again. That removes the service and WinDivert, the same as *Remove Services*.

> [!NOTE]
> The exe isn't code-signed, so Windows SmartScreen may say "Windows protected your PC". Click **More info → Run anyway**.
> Antivirus software may flag `WinDivert` as a "RiskTool". It isn't a virus; it's the traffic-filtering driver zapret needs. If needed, add the folder to your antivirus exclusions. See the [upstream notes](docs/README.upstream.md).

### Download and run on macOS

1. Download **`Zapret-App-x.y.z-macos-arm64.dmg`** from the [latest release](https://github.com/MaximKabaev/zapret-discord-youtube/releases/latest) and drag **Zapret** into Applications. Needs macOS 13+ on Apple Silicon.
2. The app isn't notarized by Apple, so the first launch is blocked. Open **System Settings → Privacy & Security** and click **Open Anyway** (or right-click the app → **Open**).
3. Press the power button. The first time, macOS asks for your password once: Zapret installs its network engine ([zapret-for-mac](https://github.com/naladwepo/zapret-for-mac)'s `zapretd`) as a background service. After that, on/off and strategy changes need no password.

To turn it off, press the button again. **Settings → Remove the network engine** removes everything from the Mac.

> [!NOTE]
> The macOS engine works with plain connections and split-tunnel VPNs. A full-tunnel VPN (all traffic through the VPN) hides the traffic from it. Fake-packet replacement and YouTube WS are Windows-only. See [zapret-for-mac's limits](https://github.com/naladwepo/zapret-for-mac/blob/main/docs/limits.md).

<div align="center">
<img src="docs/screenshots/mac-en-home.png" width="720" alt="Zapret App on macOS" />
</div>

### Features

| | |
|---|---|
| **One-click on/off** | Installs or removes the `zapret` service with your saved strategy. No menus, no numbers. |
| **Strategy finder** | Tests every strategy against Discord, YouTube, Google, Cloudflare and more, then **recommends** the best one. You see plain results ("Works", "Partly works") instead of raw pings. |
| **Saved strategy** | The strategy is a setting: choose it once and it's used every time. Changing it asks to apply, and the service is reinstalled for you. |
| **36 app and game presets** | One toggle each. **Services:** YouTube, Discord, X / Twitter, Twitch, Instagram, Facebook, LinkedIn, Medium, SoundCloud, Patreon, RuTracker / NNM-Club / Kinozal, Proton, Speedtest, Cloudflare, GitHub, Tailscale, T3 Code + Connect. **Messaging:** Telegram, WhatsApp, Signal, Viber, Snapchat, FaceTime. **Games:** Roblox, Counter-Strike 2, Dota 2, Deadlock, PUBG, Fortnite, WARDOGS, Rust, Warframe, Escape from Tarkov, Minecraft, Rainbow Six Siege, Battlefield. Presets turn on the Game Filter / IPSet settings a game needs and undo them when you turn the preset off. Services that are also blocked by IP are marked "may not work". |
| **Add any site easily** | Paste links, domains or IPs; the app cleans them up and tells you if something is already covered. You can also use **Learn from app**: start a program and the app records the addresses it connects to. |
| **All `service.bat` settings** | Game Filter (TCP / UDP / both, custom ports), IPSet mode (none / loaded / any), YouTube WS, fake-packet replacement, auto-update check. |
| **Tools** | Diagnostics with one-click fixes (BFE, TCP timestamps, stale WinDivert, conflicting services such as GoodbyeDPI), Discord cache cleanup, IPSet and hosts updates, live logs. |
| **Comfortable** | Tray icon, minimize to tray, launch at login, light / dark theme, English and Russian. |

<div align="center">
<img src="docs/screenshots/en-strategy.png" width="49%" alt="Strategy recommendations" />
<img src="docs/screenshots/en-apps.png" width="49%" alt="Apps and sites presets" />
<img src="docs/screenshots/en-add.png" width="49%" alt="Add addresses" />
<img src="docs/screenshots/en-settings.png" width="49%" alt="Settings" />
</div>

### Game tips

- **WARDOGS, Fortnite, PUBG**: the presets remove Epic domains from the exclude list and send game UDP through zapret for any server. If a game kicks you to the menu, try another recommended strategy (the WARDOGS community uses ALT 11; FAKE TLS AUTO also works for some).
- **Counter-Strike 2**: the preset downloads Valve's current relay IPs automatically.
- Anti-cheat complaining about WinDivert? Turn the bypass off while playing that game.

### FAQ

<details>
<summary><b>Does it replace <code>service.bat</code>?</b></summary>

It does everything `service.bat` does. `service.bat` and the `general*.bat` files are still in the folder, and they work with the same service and lists as the app.
</details>

<details>
<summary><b>I already use zapret-discord-youtube. How do I switch?</b></summary>

Unpack the release into a new folder and run `zapret.exe`. If a `zapret` service from the old folder is installed, the app takes over its strategy and offers to **Apply**, which reinstalls the service from the new folder. You can delete the old folder afterwards.
</details>

<details>
<summary><b>Nothing works / a site still doesn't open</b></summary>

Open **Strategy → Run tests** and use the recommended strategy. Then check **Diagnostics**. Also enable Secure DNS (DoH) in your browser or Windows, as the [upstream guide](docs/README.upstream.md) explains.
</details>

<details>
<summary><b>Where are my settings stored?</b></summary>

In the app folder: `utils/zapret-app.json` plus the same `utils/*.enabled` and `lists/*-user.txt` files `service.bat` uses. The app is fully portable.
</details>

### Building from source

Needs Windows, [Rust](https://rustup.rs), [Node.js](https://nodejs.org) LTS and Visual Studio Build Tools (C++).

```powershell
cd app
npm ci
npx tauri build --no-bundle   # -> app/src-tauri/target/release/zapret.exe
```

Copy `zapret.exe` to the repository root, next to `service.bat`. The core logic (`app/core`) is plain Rust with tests that parse the real `general*.bat` files: `cd app/core && cargo test`.

**macOS** (Apple Silicon, Xcode Command Line Tools, Rust, Node.js): `app/scripts/build-mac.sh` downloads the pinned zapret-for-mac engine (checksum-verified) and builds `Zapret.app` plus the `.dmg` into `app/release/`.

Stack: [Tauri 2](https://tauri.app), React 19 + TypeScript, Rust.

---

## Русский

Zapret App — приложение для **Windows и macOS** поверх zapret-discord-youtube от Flowseal (zapret2 / winws2 от [bol-van](https://github.com/bol-van/zapret2); на macOS — [zapret-for-mac](https://github.com/naladwepo/zapret-for-mac)). Оно умеет всё то же, что `service.bat`, но в современном интерфейсе: стратегия выбирается один раз, а обход включается и выключается одной кнопкой.

На Windows оригинальные `.bat`-файлы остались в комплекте и работают как раньше. Приложение и `service.bat` используют одну и ту же службу Windows, поэтому их можно чередовать.

<div align="center">
<img src="docs/screenshots/ru-home.png" width="820" alt="Zapret App: главный экран" />
</div>

### Скачать и запустить на Windows

1. Скачайте **`Zapret-App-x.y.z-windows.zip`** со [страницы последнего релиза](https://github.com/MaximKabaev/zapret-discord-youtube/releases/latest). В архиве всё нужное: приложение, winws2, WinDivert, списки и стратегии.
2. Распакуйте в папку, в пути которой **нет кириллицы и спецсимволов**, например `C:\Zapret`.
3. Запустите **`zapret.exe`** и подтвердите запрос прав администратора.
4. Нажмите большую кнопку питания. Готово: обход работает как служба Windows и запускается вместе с системой.

Чтобы выключить, нажмите кнопку ещё раз. Служба и WinDivert удалятся, как при *Remove Services*.

> [!NOTE]
> У exe нет цифровой подписи, поэтому SmartScreen может показать «Система Windows защитила ваш компьютер». Нажмите **Подробнее → Выполнить в любом случае**.
> Антивирус может ругаться на `WinDivert` («RiskTool»). Это не вирус, а драйвер фильтрации трафика, без которого zapret не работает. При необходимости добавьте папку в исключения. Подробнее в [оригинальной инструкции](docs/README.upstream.md).

### Скачать и запустить на macOS

1. Скачайте **`Zapret-App-x.y.z-macos-arm64.dmg`** со [страницы последнего релиза](https://github.com/MaximKabaev/zapret-discord-youtube/releases/latest) и перетащите **Zapret** в «Программы». Нужна macOS 13+ на Apple Silicon.
2. Приложение не нотарифицировано Apple, поэтому первый запуск блокируется. Откройте **Системные настройки → Конфиденциальность и безопасность** и нажмите **Всё равно открыть** (или правый клик по приложению → **Открыть**).
3. Нажмите кнопку питания. В первый раз macOS один раз спросит пароль: Zapret установит свой сетевой движок (`zapretd` из [zapret-for-mac](https://github.com/naladwepo/zapret-for-mac)) как фоновую службу. Дальше включение, выключение и смена стратегии работают без пароля.

Чтобы выключить, нажмите кнопку ещё раз. **Настройки → Удалить сетевой движок** полностью убирает его с Mac.

> [!NOTE]
> Движок для macOS работает с обычным подключением и VPN с раздельным туннелированием. Полнотуннельный VPN (весь трафик через VPN) скрывает от него трафик. Замена фейков и YouTube WS есть только на Windows. Подробнее в [ограничениях zapret-for-mac](https://github.com/naladwepo/zapret-for-mac/blob/main/docs/limits.md).

<div align="center">
<img src="docs/screenshots/mac-ru-home.png" width="720" alt="Zapret App на macOS" />
</div>

### Возможности

| | |
|---|---|
| **Вкл/выкл в один клик** | Устанавливает или удаляет службу `zapret` с сохранённой стратегией. Без меню и номеров. |
| **Подбор стратегии** | Проверяет все стратегии на Discord, YouTube, Google, Cloudflare и др. и **рекомендует** лучшую. Вместо пингов понятные результаты: «Работает», «Частично». |
| **Стратегия как настройка** | Выбираете один раз, и она используется всегда. При смене приложение предложит применить изменения и само переустановит службу. |
| **36 пресетов приложений и игр** | По одному переключателю. **Сервисы:** YouTube, Discord, X / Twitter, Twitch, Instagram, Facebook, LinkedIn, Medium, SoundCloud, Patreon, RuTracker / NNM-Club / Kinozal, Proton, Speedtest, Cloudflare, GitHub, Tailscale, T3 Code + Connect. **Мессенджеры:** Telegram, WhatsApp, Signal, Viber, Snapchat, FaceTime. **Игры:** Roblox, Counter-Strike 2, Dota 2, Deadlock, PUBG, Fortnite, WARDOGS, Rust, Warframe, Escape from Tarkov, Minecraft, Rainbow Six Siege, Battlefield. Пресет сам включает нужные игре Game Filter / IPSet и откатывает их при выключении. Сервисы, которые блокируют ещё и по IP, помечены «может не сработать». |
| **Простое добавление сайтов** | Вставьте ссылки, домены или IP: приложение очистит их и подскажет, что уже покрыто. Или **«Из приложения»**: запустите программу, и Zapret запишет адреса, к которым она подключается. |
| **Все настройки `service.bat`** | Game Filter (TCP / UDP / оба, свои порты), режим IPSet (none / loaded / any), YouTube WS, замена фейков, автопроверка обновлений. |
| **Инструменты** | Диагностика с исправлением в один клик (BFE, TCP timestamps, зависший WinDivert, конфликтующие службы вроде GoodbyeDPI), очистка кэша Discord, обновление IPSet и hosts, журнал. |
| **Удобство** | Иконка в трее, сворачивание в трей, автозапуск, светлая и тёмная темы, русский и английский. |

<div align="center">
<img src="docs/screenshots/ru-strategy.png" width="49%" alt="Рекомендации стратегий" />
<img src="docs/screenshots/ru-apps.png" width="49%" alt="Приложения и сайты" />
<img src="docs/screenshots/ru-add.png" width="49%" alt="Добавление адресов" />
<img src="docs/screenshots/ru-settings.png" width="49%" alt="Настройки" />
</div>

### Советы для игр

- **WARDOGS, Fortnite, PUBG**: пресеты убирают домены Epic из исключений и пускают игровой UDP через zapret для любых серверов. Если игра выкидывает в меню, попробуйте другую рекомендованную стратегию (сообщество WARDOGS использует ALT 11; некоторым помогает FAKE TLS AUTO).
- **Counter-Strike 2**: пресет сам скачивает актуальные IP ретрансляторов Valve.
- Античит ругается на WinDivert? Выключайте обход на время игры.

### Вопросы

<details>
<summary><b>Это замена <code>service.bat</code>?</b></summary>

Приложение умеет всё, что `service.bat`. `service.bat` и `general*.bat` по-прежнему лежат в папке и работают с той же службой и списками.
</details>

<details>
<summary><b>Я уже пользуюсь zapret-discord-youtube. Как перейти?</b></summary>

Распакуйте релиз в новую папку и запустите `zapret.exe`. Если установлена служба `zapret` из старой папки, приложение подхватит её стратегию и предложит **Применить**, чтобы переустановить службу из новой папки. Старую папку после этого можно удалить.
</details>

<details>
<summary><b>Ничего не работает / сайт всё равно не открывается</b></summary>

Откройте **Стратегия → Запустить проверку** и выберите рекомендованную стратегию. Затем загляните в **Диагностику**. Также включите безопасный DNS (DoH) в браузере или Windows, как описано в [оригинальной инструкции](docs/README.upstream.md).
</details>

<details>
<summary><b>Где хранятся настройки?</b></summary>

В папке приложения: `utils/zapret-app.json` и те же `utils/*.enabled` и `lists/*-user.txt`, что использует `service.bat`. Приложение полностью портативное.
</details>

### Сборка из исходников

Нужны Windows, [Rust](https://rustup.rs), [Node.js](https://nodejs.org) LTS и Visual Studio Build Tools (C++).

```powershell
cd app
npm ci
npx tauri build --no-bundle   # -> app/src-tauri/target/release/zapret.exe
```

Положите `zapret.exe` в корень репозитория, рядом с `service.bat`. Логика ядра (`app/core`) — обычный Rust с тестами на реальных `general*.bat`: `cd app/core && cargo test`.

**macOS** (Apple Silicon, Xcode Command Line Tools, Rust, Node.js): `app/scripts/build-mac.sh` скачивает закреплённую версию движка zapret-for-mac (с проверкой контрольной суммы) и собирает `Zapret.app` и `.dmg` в `app/release/`.

---

## Credits / Благодарности

- [**Flowseal/zapret-discord-youtube**](https://github.com/Flowseal/zapret-discord-youtube): strategies, lists and `service.bat` that this app is built on. The original guide is in [docs/README.upstream.md](docs/README.upstream.md). / Стратегии, списки и `service.bat`, на которых построено приложение.
- [**bol-van/zapret2**](https://github.com/bol-van/zapret2): the DPI-bypass engine (winws2) and Lua scripts. Please consider [supporting the author](https://github.com/bol-van/zapret2#%D0%BF%D0%BE%D0%B4%D0%B4%D0%B5%D1%80%D0%B6%D0%B0%D1%82%D1%8C-%D1%80%D0%B0%D0%B7%D1%80%D0%B0%D0%B1%D0%BE%D1%82%D1%87%D0%B8%D0%BA%D0%B0-donations). / Движок обхода DPI. Поддержите автора.
- [**WinDivert**](https://github.com/basil00/WinDivert): packet capture driver. / Драйвер перехвата пакетов.
- [**naladwepo/zapret-for-mac**](https://github.com/naladwepo/zapret-for-mac) (MIT): the macOS engine (zapretd), a native pf + BPF port of the same strategies, bundled unchanged. / Движок для macOS (zapretd), нативный порт тех же стратегий на pf + BPF, входит в комплект без изменений.

Files in [`bin`](bin) and [`lua`](lua) are unchanged from upstream; you can verify them by hash. / Файлы в `bin` и `lua` не изменены, это можно проверить по хэшам.

Licensed under the [MIT License](LICENSE.txt).
