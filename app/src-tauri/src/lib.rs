//! Tauri shell: maps `app/src/api/types.ts` commands onto `zapret_core::Engine`.
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use zapret_core::model::*;
use zapret_core::{diag, learn, runner, Engine};

type E<'a> = State<'a, Arc<Engine>>;
type R<T> = Result<T, String>;

/// Run blocking engine work off the async runtime.
async fn blocking<T: Send + 'static>(e: &Arc<Engine>, f: impl FnOnce(&Arc<Engine>) -> R<T> + Send + 'static) -> R<T> {
    let e = Arc::clone(e);
    tauri::async_runtime::spawn_blocking(move || f(&e)).await.map_err(|x| x.to_string())?
}

#[tauri::command]
async fn get_status(e: E<'_>) -> R<Status> {
    blocking(&e, |e| Ok(e.status())).await
}
#[tauri::command]
async fn turn_on(e: E<'_>) -> R<Status> {
    blocking(&e, |e| e.turn_on()).await
}
#[tauri::command]
async fn turn_off(e: E<'_>) -> R<Status> {
    blocking(&e, |e| e.turn_off()).await
}
#[tauri::command]
async fn apply_changes(e: E<'_>) -> R<Status> {
    blocking(&e, |e| e.apply_changes()).await
}
#[tauri::command]
async fn list_strategies(e: E<'_>) -> R<Vec<Strategy>> {
    blocking(&e, |e| Ok(e.list_strategies())).await
}
#[tauri::command]
async fn try_strategy(e: E<'_>, id: String) -> R<Status> {
    blocking(&e, move |e| e.try_strategy(&id)).await
}
#[tauri::command]
async fn stop_try(e: E<'_>) -> R<Status> {
    blocking(&e, |e| e.stop_try()).await
}
#[tauri::command]
async fn start_tests(e: E<'_>, opts: TestRunOptions) -> R<()> {
    blocking(&e, move |e| runner::start(e, opts)).await
}
#[tauri::command]
async fn cancel_tests(e: E<'_>) -> R<()> {
    runner::cancel(&e);
    Ok(())
}
#[tauri::command]
async fn get_test_progress(e: E<'_>) -> R<TestProgress> {
    Ok(e.test.lock().unwrap().clone())
}
#[tauri::command]
async fn get_settings(e: E<'_>) -> R<Settings> {
    blocking(&e, |e| Ok(e.get_settings())).await
}
#[tauri::command]
async fn update_settings(e: E<'_>, patch: SettingsPatch) -> R<Settings> {
    blocking(&e, move |e| e.update_settings(patch)).await
}
#[tauri::command]
async fn get_fakes(e: E<'_>) -> R<FakesInfo> {
    blocking(&e, |e| Ok(e.get_fakes())).await
}
#[tauri::command]
async fn set_fake(e: E<'_>, kind: String, name: String) -> R<FakesInfo> {
    blocking(&e, move |e| e.set_fake(&kind, &name)).await
}
#[tauri::command]
async fn list_presets(e: E<'_>) -> R<Vec<Preset>> {
    blocking(&e, |e| Ok(e.list_presets())).await
}

#[derive(serde::Serialize)]
struct PresetsAndSettings {
    presets: Vec<Preset>,
    settings: Settings,
}
#[tauri::command]
async fn set_preset_enabled(e: E<'_>, id: String, enabled: bool) -> R<PresetsAndSettings> {
    blocking(&e, move |e| e.set_preset_enabled(&id, enabled).map(|(presets, settings)| PresetsAndSettings { presets, settings })).await
}
#[tauri::command]
async fn get_custom_entries(e: E<'_>) -> R<CustomEntries> {
    blocking(&e, |e| Ok(e.get_custom_entries())).await
}
#[tauri::command]
async fn parse_entries(e: E<'_>, text: String) -> R<Vec<ParsedEntry>> {
    blocking(&e, move |e| Ok(e.parse_entries(&text))).await
}
#[tauri::command]
async fn add_entries(e: E<'_>, values: Vec<String>, list: String) -> R<CustomEntries> {
    blocking(&e, move |e| e.add_entries(&values, &list)).await
}
#[tauri::command]
async fn remove_entry(e: E<'_>, value: String, list: String) -> R<CustomEntries> {
    blocking(&e, move |e| e.remove_entry(&value, &list)).await
}
#[tauri::command]
async fn list_processes(e: E<'_>) -> R<Vec<RunningProcess>> {
    blocking(&e, |_| Ok(learn::list_processes())).await
}
#[tauri::command]
async fn start_learn(e: E<'_>, pid: u32, seconds: u32) -> R<()> {
    blocking(&e, move |e| learn::start(e, pid, seconds)).await
}
#[tauri::command]
async fn stop_learn(e: E<'_>) -> R<()> {
    learn::stop(&e);
    Ok(())
}
#[tauri::command]
async fn get_learn_progress(e: E<'_>) -> R<LearnProgress> {
    Ok(e.learn.lock().unwrap().clone())
}
#[tauri::command]
async fn run_diagnostics(e: E<'_>) -> R<Vec<DiagnosticCheck>> {
    blocking(&e, |e| Ok(diag::run(e))).await
}
#[tauri::command]
async fn apply_fix(e: E<'_>, fix_id: String) -> R<Vec<DiagnosticCheck>> {
    blocking(&e, move |e| {
        diag::apply_fix(e, &fix_id)?;
        Ok(diag::run(e))
    })
    .await
}
#[tauri::command]
async fn clear_discord_cache(e: E<'_>) -> R<Vec<String>> {
    blocking(&e, |_| Ok(diag::clear_discord_cache())).await
}
#[tauri::command]
async fn check_updates(e: E<'_>) -> R<UpdateInfo> {
    blocking(&e, |e| Ok(e.check_updates())).await
}
#[tauri::command]
async fn update_ipset_list(e: E<'_>) -> R<()> {
    blocking(&e, |e| e.update_ipset_list()).await
}
#[tauri::command]
async fn check_hosts(e: E<'_>) -> R<HostsInfo> {
    blocking(&e, |e| Ok(e.check_hosts())).await
}
#[tauri::command]
async fn apply_hosts(e: E<'_>) -> R<HostsInfo> {
    blocking(&e, |e| e.apply_hosts()).await
}
#[tauri::command]
async fn get_logs(e: E<'_>) -> R<Vec<LogLine>> {
    #[cfg(target_os = "macos")]
    {
        // The engine daemon keeps its own log; show its recent lines too.
        return blocking(&e, |e| {
            let mut v = e.get_logs();
            let ts = v.last().map(|l| l.ts.clone()).unwrap_or_default();
            v.extend(e.engine_logs(300).into_iter().map(|text| LogLine { ts: ts.clone(), level: LogLevel::Info, source: LogSource::Winws, text }));
            Ok(v)
        })
        .await;
    }
    #[cfg(not(target_os = "macos"))]
    Ok(e.get_logs())
}
/// macOS: remove the engine daemon from this Mac. Windows: Turn off already removes the service.
#[tauri::command]
async fn uninstall_engine(e: E<'_>) -> R<Status> {
    #[cfg(target_os = "macos")]
    return blocking(&e, |e| e.uninstall_engine()).await;
    #[cfg(not(target_os = "macos"))]
    blocking(&e, |e| e.turn_off()).await
}
#[tauri::command]
async fn open_external(url: String) -> R<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only web links can be opened".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}
#[tauri::command]
async fn open_folder(e: E<'_>, which: String) -> R<()> {
    let p = match which.as_str() {
        "lists" => e.root.join("lists"),
        "results" => e.root.join("utils").join("test results"),
        _ => e.root.clone(),
    };
    let _ = std::fs::create_dir_all(&p);
    tauri_plugin_opener::open_path(p.to_string_lossy().to_string(), None::<&str>).map_err(|e| e.to_string())
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Zapret", true, None::<&str>)?;
    let on = MenuItem::with_id(app, "on", "Turn bypass on", true, None::<&str>)?;
    let off = MenuItem::with_id(app, "off", "Turn bypass off", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &sep, &on, &off, &sep2, &quit])?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("icon"))
        .tooltip("Zapret")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| {
            let engine = app.state::<Arc<Engine>>().inner().clone();
            match ev.id().as_ref() {
                "open" => show_main(app),
                "on" => {
                    std::thread::spawn(move || {
                        let _ = engine.turn_on();
                    });
                }
                "off" => {
                    std::thread::spawn(move || {
                        let _ = engine.turn_off();
                    });
                }
                "quit" => {
                    engine.shutdown();
                    app.exit(0);
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let minimized = std::env::args().any(|a| a == "--minimized");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            #[cfg(not(target_os = "macos"))]
            let (root, res) = {
                let exe_dir = std::env::current_exe()?.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                let root = zapret_core::find_root(&exe_dir).unwrap_or(exe_dir);
                (root.clone(), root)
            };
            // macOS: the engine ships in the bundle; the app keeps its state in Application Support.
            #[cfg(target_os = "macos")]
            let (root, res) = (zapret_core::default_root(), app.path().resource_dir()?.join("zapret-mac"));
            let handle = app.handle().clone();
            let engine = Engine::new_with_resources(
                root,
                res,
                include_str!("../../presets.json"),
                &app.package_info().version.to_string(),
                Box::new(move |ev, payload| {
                    let _ = handle.emit(ev, payload);
                }),
            );
            app.manage(engine);
            build_tray(app.handle())?;
            if let Some(w) = app.get_webview_window("main") {
                if minimized {
                    let _ = w.hide();
                } else {
                    let _ = w.show();
                }
            }
            // Keep the status pill fresh even when something changes outside the app.
            let h = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(4));
                if let Some(e) = h.try_state::<Arc<Engine>>() {
                    e.emit_status();
                }
            });
            Ok(())
        })
        .on_window_event(|w, ev| {
            if let WindowEvent::CloseRequested { api, .. } = ev {
                let e = w.app_handle().state::<Arc<Engine>>();
                if e.cfg.lock().unwrap().app.close_to_tray {
                    api.prevent_close();
                    let _ = w.hide();
                } else {
                    e.shutdown();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_status, turn_on, turn_off, apply_changes, list_strategies, try_strategy, stop_try, start_tests, cancel_tests,
            get_test_progress, get_settings, update_settings, get_fakes, set_fake, list_presets, set_preset_enabled,
            get_custom_entries, parse_entries, add_entries, remove_entry, list_processes, start_learn, stop_learn,
            get_learn_progress, run_diagnostics, apply_fix, clear_discord_cache, check_updates, update_ipset_list,
            check_hosts, apply_hosts, get_logs, open_external, open_folder, uninstall_engine
        ])
        .build(tauri::generate_context!())
        .expect("error while running Zapret")
        .run(|_app, _ev| {
            // macOS: clicking the Dock icon brings the window back after "close to tray".
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _ev {
                show_main(_app);
            }
        });
}
