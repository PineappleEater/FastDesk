import { createContext, createElement, useContext } from "react";
import type { ReactNode } from "react";
import type { AppLang } from "./types";

export const LANG_STORAGE_KEY = "fastdesk_lang_v1";

export function normalizeLanguage(raw?: string | null): AppLang {
  const clean = (raw ?? "").trim().toLowerCase();
  if (clean === "en" || clean.startsWith("en-") || clean.startsWith("en_")) {
    return "en";
  }
  return "zh-CN";
}

export function loadSavedLanguage(): AppLang {
  try {
    return normalizeLanguage(localStorage.getItem(LANG_STORAGE_KEY));
  } catch {
    return "zh-CN";
  }
}

export function saveLanguageLocal(lang: string): AppLang {
  const norm = normalizeLanguage(lang);
  try {
    localStorage.setItem(LANG_STORAGE_KEY, norm);
  } catch {
    // ignore
  }
  return norm;
}

const BACKEND_EXACT_EN: Record<string, string> = {
  "局域网直连": "LAN Direct",
  "FastDesk P2P · 局域网": "FastDesk P2P · LAN",
  "FastDesk P2P (中继)": "FastDesk P2P (Relay)",
  "FastDesk P2P 直连": "FastDesk P2P Direct",
  "Tailscale 局域网": "Tailscale LAN",
  "Tailscale 中继": "Tailscale Relay",
  "Tailscale 直连": "Tailscale Direct",
  "加密中继 (Relay)": "Encrypted Relay",
  "私有中继 (Relay)": "Custom Relay",
  "默认中继 (香港)": "Default Relay (HK)",
  "经 FastDesk 香港默认中继（端到端加密）": "Via FastDesk HK default relay (E2E encrypted)",
  "当前活跃 QUIC 加密中继 (香港)": "Active QUIC encrypted relay (HK)",
  "当前活跃 Core QUIC 加密中继 (香港)": "Active Core QUIC encrypted relay (HK)",
  "FastDesk 香港默认中继可用（端到端加密）": "FastDesk HK default relay available (E2E encrypted)",
  "经 FastDesk 香港默认中继兜底": "Fallback via FastDesk HK default relay",
  "云端发现": "Cloud Discovery",
  "私有信令": "Private Rendezvous",
  "自动优选": "Auto Best",
  "QUIC 直连": "QUIC Direct",
  "超级屏": "Super Screen",
  "虚拟屏": "Virtual Display",
  "虚拟扩展屏": "Virtual Extended",
  "物理屏": "Physical Display",
  "主显示器": "Primary Display",
  "已解锁": "Unlocked",
  "[剪贴板内容]": "[Clipboard Item]",
};

export function localizeBackendText(raw: string, lang: AppLang): string {
  if (!raw || lang !== "en") return raw;
  const trimmed = raw.trim();
  if (BACKEND_EXACT_EN[trimmed]) {
    return BACKEND_EXACT_EN[trimmed];
  }
  if (trimmed.startsWith("Tailscale 中继 (")) {
    return trimmed.replace("Tailscale 中继 (", "Tailscale Relay (");
  }
  if (trimmed.startsWith("加密中继 (")) {
    return trimmed.replace("加密中继 (", "Encrypted Relay (");
  }
  if (trimmed.startsWith("经私有中继 ")) {
    return trimmed.replace("经私有中继 ", "Via custom relay ");
  }
  if (trimmed.startsWith("经自建节点 ")) {
    return trimmed.replace("经自建节点 ", "Via custom node ");
  }
  if (trimmed.startsWith("经 ")) {
    return trimmed.replace("经 ", "Via ");
  }
  if (trimmed.startsWith("截图")) {
    return trimmed.replace(/^截图\s*·?\s*/, "Screenshot · ");
  }
  if (trimmed.startsWith("显示器 ")) {
    return trimmed.replace(/^显示器\s+/, "Display ");
  }
  return raw;
}

export interface I18nValue {
  lang: AppLang;
  isEn: boolean;
  tr: (zh: string, en: string) => string;
  loc: (raw: string) => string;
}

const DEFAULT_I18N: I18nValue = {
  lang: "zh-CN",
  isEn: false,
  tr: (zh) => zh,
  loc: (raw) => raw,
};

export const I18nContext = createContext<I18nValue>(DEFAULT_I18N);

export function I18nProvider({
  lang,
  children,
}: {
  lang: AppLang;
  children: ReactNode;
}) {
  const value: I18nValue = {
    lang,
    isEn: lang === "en",
    tr: (zh, en) => (lang === "en" ? en : zh),
    loc: (raw) => localizeBackendText(raw, lang),
  };
  return createElement(I18nContext.Provider, { value }, children);
}

export function useI18n(): I18nValue {
  return useContext(I18nContext);
}
