import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ZapretApi, ZapretEvents } from "./types";

// Tauri maps camelCase arg keys to the Rust command's snake_case params.
export const tauriApi: ZapretApi = {
  getStatus: () => invoke("get_status"),
  turnOn: () => invoke("turn_on"),
  turnOff: () => invoke("turn_off"),
  applyChanges: () => invoke("apply_changes"),

  listStrategies: () => invoke("list_strategies"),
  tryStrategy: (id) => invoke("try_strategy", { id }),
  stopTry: () => invoke("stop_try"),
  startTests: (opts) => invoke("start_tests", { opts }),
  cancelTests: () => invoke("cancel_tests"),
  getTestProgress: () => invoke("get_test_progress"),

  getSettings: () => invoke("get_settings"),
  updateSettings: (patch) => invoke("update_settings", { patch }),
  getFakes: () => invoke("get_fakes"),
  setFake: (kind, name) => invoke("set_fake", { kind, name }),

  listPresets: () => invoke("list_presets"),
  setPresetEnabled: (id, enabled) => invoke("set_preset_enabled", { id, enabled }),
  getCustomEntries: () => invoke("get_custom_entries"),
  parseEntries: (text) => invoke("parse_entries", { text }),
  addEntries: (values, list) => invoke("add_entries", { values, list }),
  removeEntry: (value, list) => invoke("remove_entry", { value, list }),
  listProcesses: () => invoke("list_processes"),
  startLearn: (pid, seconds) => invoke("start_learn", { pid, seconds }),
  stopLearn: () => invoke("stop_learn"),
  getLearnProgress: () => invoke("get_learn_progress"),

  runDiagnostics: () => invoke("run_diagnostics"),
  applyFix: (fixId) => invoke("apply_fix", { fixId }),
  clearDiscordCache: () => invoke("clear_discord_cache"),
  checkUpdates: () => invoke("check_updates"),
  updateIpsetList: () => invoke("update_ipset_list"),
  checkHosts: () => invoke("check_hosts"),
  applyHosts: () => invoke("apply_hosts"),
  getLogs: () => invoke("get_logs"),
  uninstallEngine: () => invoke("uninstall_engine"),
  openExternal: (url) => invoke("open_external", { url }),
  openFolder: (which) => invoke("open_folder", { which }),
};

export const tauriEvents: ZapretEvents = {
  on(event, cb) {
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    listen(event, (e) => cb(e.payload as never)).then((u) => {
      if (cancelled) u();
      else unlisten = u;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  },
};
