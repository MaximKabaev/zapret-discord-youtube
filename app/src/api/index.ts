import type { ZapretApi, ZapretEvents } from "./types";
import { tauriApi, tauriEvents } from "./tauri";
import { mockApi, mockEvents } from "./mock";

export * from "./types";

/** Real backend inside the Tauri app, mock in a plain browser (npm run dev) or with ?mock. */
const useMock =
  typeof window === "undefined" ||
  !("__TAURI_INTERNALS__" in window) ||
  new URLSearchParams(window.location.search).has("mock");

export const api: ZapretApi = useMock ? mockApi : tauriApi;
export const events: ZapretEvents = useMock ? mockEvents : tauriEvents;
export const isMock = useMock;
