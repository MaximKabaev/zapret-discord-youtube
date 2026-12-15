# Zapret GUI app: plan

Fork: https://github.com/MaximKabaev/zapret-discord-youtube (branch `app-ui`)
Upstream: https://github.com/Flowseal/zapret-discord-youtube (remote `upstream`)

## 1. What the repo is today

There is no program of its own. It's a Windows bundle of:

| Part | What it does |
|---|---|
| `bin/winws2.exe` + `WinDivert` | The actual DPI-bypass engine (from bol-van/zapret2). Needs admin. |
| `general*.bat` (24 files) | Each is one "strategy": one long `winws2.exe` command line with different desync args. |
| `service.bat` (1363 lines) | Interactive menu: install/remove Windows service, status, Game Filter, IPSet mode, YouTube WS mode, auto-update, replace fakes, update ipset/hosts, diagnostics, tests. |
| `utils/test zapret.ps1` (1100 lines) | Runs each strategy in turn, curls targets from `utils/targets.txt` (or a DPI suite), and scores them. |
| `lists/*.txt`, `lua/*.lua`, `bin/*.bin` | Host/IP lists, Lua desync scripts, fake payloads. |

State is kept in plain files: `utils/game_filter.enabled`, `utils/youtube_ws.enabled`,
`utils/check_updates.enabled`, the contents of `lists/ipset-all.txt` (none/any/loaded),
and the registry value `HKLM\...\Services\zapret\zapret-discord-youtube` (the installed strategy name).

**Upstream moves fast** (57 commits since Sep 2026; strategies change often).
So the main design rule is:

> **Don't touch upstream files. The app reads the `.bat` files and state files at runtime,
> and keeps them in the same format.** Then `git merge upstream/main` stays conflict-free, new
> strategies show up in the app automatically, and `service.bat` and the app can be used
> side by side.

## 2. Stack

**Tauri 2 (Rust backend) + React + TypeScript + Vite frontend.**

- Small portable `.exe` (~8–12 MB). It uses WebView2, which Win10/11 already has.
- Rust can talk to the Service Control Manager, the registry and processes directly. No
  more piping through `sc`/`reg`/`findstr`/PowerShell plus `chcp`.
- A web frontend makes a clean split for the UI sub-agent. It builds against a typed API
  with a mock backend, so it can be developed and previewed in a browser without Windows.
- Tray icon, single instance and an admin manifest are standard Tauri features.

Considered and not chosen: C#/WPF (bigger output, XAML work is harder to split off),
Electron (~150 MB just to wrap a 200 KB exe).

## 3. Layout

```
app/
  src-tauri/            Rust: Tauri shell + commands            (me)
    src/core/           platform-independent logic, unit-tested on Linux
      strategy.rs       parse general*.bat -> winws2 args + profile list
      settings.rs       game filter / ipset / youtube-ws / auto-update files
      lists.rs          user list files
    src/win/            Windows-only: service, process, registry, diagnostics
    src/commands.rs     #[tauri::command] surface (matches api.ts)
  src/                  React UI                                 (Astra 6.3)
    api/types.ts        shared contract (written first, by me)
    api/tauri.ts        real impl -> invoke()
    api/mock.ts         fake impl for browser dev
  package.json
docs/APP_PLAN.md
```

The built `zapret.exe` ships **in the repo root next to `bin/`, `lists/`, `lua/`**, so the
release zip is the same as upstream's plus one exe. The `.bat` files stay, so the terminal
version keeps working.

## 4. Backend scope (me)

Rust ports of what `service.bat` / `general*.bat` do:

1. **Strategy discovery and parsing.** Port the arg extraction from `:service_install`: find the
   `start ... winws2.exe` line, join `^` continuations, substitute `%BIN% %LISTS% %LUA%
   %GameFilter*% %YoutubeWS*%`. Also extract each `--name="..."` profile, so the UI can show
   what a strategy covers (Discord Voice, YouTube, Game TCP…). Unit tests run on all 24 real
   `.bat` files, plus a snapshot test that diffs against what `service.bat` would produce.
2. **Run / stop.** Spawn `winws2.exe` hidden (no console window). Stream stdout/stderr to a log
   panel. Track the PID, kill on stop, and detect crashes. Refuse to start while the `zapret`
   service is running (same rule as `status_zapret`). Also enable TCP timestamps, as `:tcp_enable` does.
3. **Service.** Install/reinstall/remove `zapret`, written exactly as `service.bat` writes it
   (same `binPath`, same registry value), plus WinDivert/WinDivert14 cleanup. Status of
   zapret, WinDivert and the winws2 process.
4. **Settings.** Game Filter (mode + validated port ranges), IPSet mode (none/any/loaded with
   the `.backup` dance), YouTube WS mode, auto-update flag, replace active fakes
   (SHA-256 match to find the current fake).
5. **Lists.** Read/write `list-general-user.txt`, `list-exclude-user.txt`,
   `ipset-exclude-user.txt`, and create the defaults the same way `:load_user_lists` does.
6. **Updates.** Check `version.txt`, update `ipset-all.txt`, and check the hosts file. The
   hosts file is shown as a diff with an "apply" button that backs it up first. Upstream only
   opens Notepad.
7. **Diagnostics.** Each check returns `{id, status: ok|warn|fail, message, link?, fix?}`:
   BFE, proxy, TCP timestamps, Adguard, Killer, Intel Connectivity, Check Point,
   SmartByte, Cyrillic path, OneDrive, missing `.sys`, VPN services, DoH, hosts YouTube
   entries, orphaned WinDivert, conflicting bypass services. Fixes are buttons, not
   Y/N prompts. Discord cache clearing is a separate action.
8. **Tests.** A native port of `test zapret.ps1` standard mode: for each selected strategy,
   start it, run HTTP/TLS1.2/TLS1.3 checks plus ping against `targets.txt` in parallel, stop
   it, and stream progress events to the UI. Then restore whatever was running before. DPI
   suite mode comes second. This is the biggest backend item, so it's a later phase.
9. **App shell.** `requireAdministrator` manifest, single instance, tray (start/stop,
   switch strategy, open, quit), close-to-tray, optional "start app with Windows" (a
   scheduled task with highest privileges, which avoids a UAC prompt on every boot).

## 5. UI scope (Astra 6.3 sub-agent)

Astra works only in `app/src/`, against `api/types.ts` + `api/mock.ts`. Screens:

- **Home.** A big on/off toggle, the current strategy, and status pills (bypass running,
  service, WinDivert). Quick strategy switcher. Warnings banner fed from diagnostics.
- **Strategies.** A list of all `general*.bat` with profile chips and last test score.
  Actions: Run, Install as service, Test.
- **Tests.** Pick strategies, start, live per-target results grid, ranked summary,
  "use best" button.
- **Settings.** Game Filter (mode + port ranges), IPSet mode, YouTube WS mode, auto-update,
  active fakes.
- **Lists.** Editors for the three user lists, with validation (domain / IP / CIDR).
- **Diagnostics.** A checklist with fix buttons; clear Discord cache.
- **Logs.** Live winws2 output.
- **About / Updates.**
- Russian + English (default: Russian, since that's who uses this), and a dark/light theme.

My job for the UI: write the contract first, review Astra's output, and wire it up to the
real backend.

## 6. Phases

| # | Phase | Who | Verified where |
|---|---|---|---|
| 0 | Fork, plan | me | done |
| 1 | Scaffold Tauri app, write `api/types.ts` contract and mock | me | Linux |
| 2 | Core: strategy parser, settings, lists, plus unit tests on the real bat files | me | Linux |
| 3 | UI pass 1: Home, Strategies, Settings, Lists, Logs on mock | Astra | browser preview |
| 4 | Windows layer: run/stop, service, status, tray, admin manifest | me | **Windows** |
| 5 | Wire UI to real backend; first end-to-end build | me | **Windows** |
| 6 | Diagnostics + updates/hosts/ipset + fakes | me + Astra (screens) | **Windows** |
| 7 | Native test runner + Tests screen | me + Astra | **Windows** |
| 8 | Packaging: GitHub Actions `windows-latest` builds the exe, release zip = upstream bundle + exe | me | CI |
| 9 | Polish: i18n, edge cases, upstream-merge check | both | Windows |

Phases 1–3 need no Windows. Phase 4 is where I'll need your machine.

## 7. Testing on your Windows machine

What I'll need there:
- Rust (rustup, MSVC toolchain), Node LTS, VS Build Tools (C++ workload); I can install these.
- Admin rights (WinDivert and services need them).
- Antivirus exclusion for the working folder (WinDivert gets flagged as RiskTool).

Checks I'll run per phase: each strategy starts and stops cleanly with no orphaned
`winws2`/WinDivert; service install and remove work and `service.bat` "Check Status" agrees;
settings changed in the app show up in `service.bat` and the other way round; tests produce
the same ranking as `test zapret.ps1`; tray behavior; nothing changes in upstream files.

## 8. Risks / decisions

- **UAC on every launch.** It can't be avoided for the elevated exe itself. Mitigation:
  autostart via a scheduled task.
- **SmartScreen / antivirus.** An unsigned exe that loads a driver will be flagged.
  There's no code-signing certificate, so this is documented in the README.
- **Upstream changes the `.bat` format.** The parser is tested against the real files and
  fails loudly ("couldn't parse X") instead of guessing. CI can re-run the parser tests
  after each upstream merge.
- **Hosts file writes.** Upstream deliberately doesn't write the hosts file. We do it only
  on an explicit click, and with a backup.
- **License.** MIT (zapret/Flowseal) + WinDivert LGPL/GPL. The app adds MIT code; credits stay
  in About.
