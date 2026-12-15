import { useRef, useEffect, type ReactNode } from "react";
import { X, Check, Minus } from "lucide-react";
import {
  siYoutube,
  siDiscord,
  siGithub,
  siCloudflare,
  siTailscale,
  siFortnite,
  siPubg,
  siCounterstrike,
} from "simple-icons";
import type { Settings, Strategy } from "./api";
export const pages = {
  home: ["Главная", "Home"],
  strategy: ["Стратегия", "Strategy"],
  apps: ["Приложения и сайты", "Apps & sites"],
  settings: ["Настройки", "Settings"],
  diagnostics: ["Диагностика", "Diagnostics"],
  updates: ["Обновления", "Updates"],
  logs: ["Журнал", "Logs"],
} as const;
export type Page = keyof typeof pages;
export type Lang = Settings["app"]["language"];
export const translate = (lang: Lang) => (ru: string, en: string) =>
  lang === "ru" ? ru : en;
export type T = ReturnType<typeof translate>;
export type Run = (
  action: () => Promise<unknown>,
  message?: string,
) => Promise<void>;
export function label(s: Strategy | undefined, t: T) {
  return s?.id === "general"
    ? t("Основная", "Default")
    : (s?.label ?? t("Выбрать стратегию", "Choose strategy"));
}
const logos: Record<string, typeof siGithub> = {
  youtube: siYoutube,
  discord: siDiscord,
  github: siGithub,
  cloudflare: siCloudflare,
  tailscale: siTailscale,
  fortnite: siFortnite,
  pubg: siPubg,
  counterstrike: siCounterstrike,
};
export function Logo({ icon, name }: { icon: string; name: string }) {
  const logo = logos[icon];
  return (
    <span
      title={name}
      className={"logo " + icon}
      style={{
        color: ["youtube", "discord", "cloudflare", "pubg"].includes(icon)
          ? "#" + logo.hex
          : undefined,
      }}
    >
      {logo ? (
        <svg
          viewBox="0 0 24 24"
          fill="currentColor"
          role="img"
          aria-label={name}
        >
          <path d={logo.path} />
        </svg>
      ) : icon === "t3code" ? (
        "T3"
      ) : (
        "W"
      )}
    </span>
  );
}
export function Toggle({
  name,
  on,
  set,
  disabled = false,
}: {
  name: string;
  on: boolean;
  set: () => void;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-label={name}
      aria-checked={on}
      className="toggle"
      disabled={disabled}
      onClick={set}
    />
  );
}
export function Row({
  title,
  hint,
  children,
}: {
  title: ReactNode;
  hint?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className="row">
      <div className="grow">
        <strong>{title}</strong>
        {hint && <small>{hint}</small>}
      </div>
      {children}
    </div>
  );
}
export function Modal({
  title,
  close,
  children,
  t,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
  t: T;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current!;
    el.showModal();
    return () => el.close();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
    >
      <div className="line">
        <h2 className="grow">{title}</h2>
        <button
          aria-label={t("Закрыть", "Close")}
          className="icon"
          onClick={close}
        >
          <X />
        </button>
      </div>
      {children}
    </dialog>
  );
}
export function Result({ value }: { value: string }) {
  return value === "ok" ? (
    <Check className="good" />
  ) : value === "partial" || value === "warn" ? (
    <Minus className="warn" />
  ) : (
    <X className="bad" />
  );
}
