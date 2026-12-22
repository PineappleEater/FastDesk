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

const LANG_SYSTEM_KEY = "fastdesk_lang_system_v1";

export function systemLanguage(): AppLang {
  return navigator.language.toLowerCase().startsWith("zh") ? "zh-CN" : "en";
}

/** True when the user chose System, or has not chosen a language yet. */
export function followsSystemLanguage(): boolean {
  try {
    return localStorage.getItem(LANG_SYSTEM_KEY) === "1" || localStorage.getItem(LANG_STORAGE_KEY) === null;
  } catch {
    return false;
  }
}

export function saveFollowsSystemLanguage(on: boolean) {
  try {
    localStorage.setItem(LANG_SYSTEM_KEY, on ? "1" : "0");
  } catch {
    // ignore
  }
}

export function loadSavedLanguage(): AppLang {
  if (followsSystemLanguage()) return systemLanguage();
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

export function normalizeRelayUrl(raw?: string | null): string {
  const trimmed = (raw ?? "").trim().replace(/\/+$/, "");
  if (!trimmed) return "";
  const idx = trimmed.indexOf("://");
  if (idx > 0) {
    const scheme = trimmed.slice(0, idx).toLowerCase();
    const rest = trimmed.slice(idx + 3);
    const slash = rest.indexOf("/");
    const host = slash >= 0 ? rest.slice(0, slash).toLowerCase() : rest.toLowerCase();
    const path = slash >= 0 ? rest.slice(slash) : "";
    return `${scheme}://${host}${path}`;
  }
  return trimmed;
}

const BACKEND_EXACT_EN: Record<string, string> = {
  "远端地址只能是主机名或 IP": "The remote address must be a host name or an IP",
  "地址只能是主机名或 IP": "The address must be a host name or an IP",
  "用户名含有不支持的字符": "The user name has unsupported characters",
  "端口必须在 1 到 65535 之间": "Ports must be between 1 and 65535",
  "每台设备最多保存 64 条规则": "Up to 64 rules can be saved per device",
  "规则已不存在": "The rule no longer exists",
  "局域网直连": "LAN Direct",
  "P2P 直连": "P2P Direct",
  "P2P 直连 · 局域网": "P2P Direct · LAN",
  "P2P 直连 · 经 Tailscale": "P2P Direct · via Tailscale",
  "P2P 未打通 · 经中继": "P2P not punched · via relay",
  "Tailscale · 局域网": "Tailscale · LAN",
  "Tailscale · DERP 中继": "Tailscale · DERP relay",
  "中继": "Relay",
  "正在打洞，暂未打通": "Hole punching, no direct path yet",
  "正在建立探测连接": "Opening the probe connection",
  "探测连接失败，稍后自动重试": "Probe connection failed, retrying automatically",
  "当前会话经中继，直连暂未打通": "The session is on the relay; no direct path yet",
  "未打通：两端网络不支持 UDP 打洞（常见于对称型或运营商级 NAT），可用中继或 Tailscale":
    "Not punched: these networks block UDP hole punching (symmetric or carrier-grade NAT). Use the relay or Tailscale.",
  "P2P 直连暂不可用。线路已锁定，未切换到中继。可在线路菜单中选择「自动」或中继。":
    "P2P Direct is unavailable. The route is pinned, so FastDesk did not switch to a relay. Choose Auto or a relay in the route menu.",
  "P2P 直连暂不可用，保持当前线路": "P2P Direct is unavailable. Keeping the current route.",
  "FastDesk P2P · 局域网": "FastDesk P2P · LAN",
  "FastDesk P2P (中继)": "FastDesk P2P (Relay)",
  "FastDesk P2P 直连": "FastDesk P2P Direct",
  "Tailscale 局域网": "Tailscale LAN",
  "Tailscale 中继": "Tailscale Relay",
  "Tailscale 直连": "Tailscale Direct",
  "加密中继 (Relay)": "Encrypted Relay",
  "私有中继 (Relay)": "Custom Relay",
  "默认中继 (深圳)": "Default Relay (SZ)",
  "深圳 · 阿里云": "Shenzhen · Aliyun",
  "中继 · 深圳 · 阿里云": "Relay · Shenzhen · Aliyun",
  "深圳": "SZ",
  "经 FastDesk 深圳默认中继（端到端加密）": "Via FastDesk Shenzhen default relay (E2E encrypted)",
  "当前活跃 QUIC 加密中继 (深圳)": "Active QUIC encrypted relay (SZ)",
  "当前活跃 Core QUIC 加密中继 (深圳)": "Active Core QUIC encrypted relay (SZ)",
  "FastDesk 深圳默认中继可用（端到端加密）": "FastDesk Shenzhen default relay available (E2E encrypted)",
  "经 FastDesk 深圳默认中继兜底": "Fallback via FastDesk Shenzhen default relay",
  "默认中继 (香港)": "Default Relay (HK)",
  "香港 · 阿里云": "Hong Kong · Aliyun",
  "中继 · 香港 · 阿里云": "Relay · Hong Kong · Aliyun",
  "香港": "HK",
  "经 FastDesk 香港默认中继（端到端加密）": "Via FastDesk HK default relay (E2E encrypted)",
  "当前活跃 QUIC 加密中继 (香港)": "Active QUIC encrypted relay (HK)",
  "当前活跃 Core QUIC 加密中继 (香港)": "Active Core QUIC encrypted relay (HK)",
  "当前活跃加密中继": "Active encrypted relay",
  "FastDesk 香港默认中继可用（端到端加密）": "FastDesk HK default relay available (E2E encrypted)",
  "经 FastDesk 香港默认中继兜底": "Fallback via FastDesk HK default relay",
  "可尝试 QUIC 直连打洞（当前 NAT 受限）": "QUIC P2P Direct retryable (NAT restricted)",
  "可尝试 QUIC 直连打洞（当前会话走中继）": "QUIC P2P Direct available (session on relay)",
  "QUIC 打洞直连（端到端加密）": "QUIC P2P Direct (E2E encrypted)",
  "当前 NAT 未打通直连（将回退中继）": "Direct punch blocked by NAT (fallback to relay)",
  "同步工作区密钥后启用免 Tailscale 打洞": "Sync workspace key to enable P2P Direct",
  "工作区已开启「仅限纯直连」": "Direct P2P Only is enabled in workspace",
  "已启用「仅使用点对点直连」": "Direct P2P Only enabled",
  "纯直连模式（已禁用中继）": "Direct P2P Only (relay disabled)",
  "已建立加密中继隧道": "Encrypted relay tunnel established",
  "未启用任何中继服务器": "No relay servers enabled",
  "设备当前离线": "Device offline",
  "已停用": "Disabled",
  "测速超时或不可达": "Probe timeout or unreachable",
  "云端发现": "Cloud Discovery",
  "私有信令": "Private Rendezvous",
  "自动": "Auto",
  "自动优选": "Auto",
  "QUIC 直连": "QUIC Direct",
  "当前活跃 Core QUIC 直连": "Active Core QUIC Direct",
  "当前活跃 QUIC 直连": "Active QUIC Direct",
  "正在查找可用线路...": "Finding a route...",
  "正在探测可用网络路径...": "Finding a route...",
  "查找线路": "Route",
  "验证设备": "Verify",
  "设置画面": "Display",
  "启动解码": "Decode",
  "查找中": "Searching",
  "验证中": "Verifying",
  "设置中": "Setting up",
  "解码中": "Decoding",
  "就绪": "Ready",
  "未就绪": "Not ready",
  "失败": "Failed",
  "证书异常": "Certificate error",
  "正在建立连接...": "Connecting...",
  "中继可达，正在尝试直连…": "Relay reached. Trying a direct connection…",
  "正在确认线路…": "Confirming route…",
  "正在设置远端屏幕…": "Setting up the remote display…",
  "远端处于锁屏，正在自动解锁...": "The host is locked; unlocking...",
  "已连接，正在启动解码...": "Connected; starting the decoder...",
  "画面已就绪，正在打开窗口...": "Video ready; opening the window...",
  "正在改用兼容方式连接...": "Switching to compatibility mode...",
  "正在验证设备并协商画质...": "Verifying the device and negotiating quality...",
  "QUIC 直连已就绪": "QUIC Direct ready",
  "超级屏": "Virtual Display",
  "虚拟屏": "Virtual Display",
  "虚拟扩展屏": "Extended Virtual",
  "外部虚拟屏": "External Virtual Display",
  "物理屏": "Physical Display",
  "主显示器": "Primary Display",
  "已解锁": "Unlocked",
  "[剪贴板内容]": "[Clipboard Item]",
};

// Display names sent by hosts that run an older version.
const LEGACY_ZH: Record<string, string> = {
  "超级屏": "虚拟屏",
};

export function localizeBackendText(raw: string, lang: AppLang): string {
  if (!raw) return raw;
  if (lang !== "en") return LEGACY_ZH[raw.trim()] ?? raw;
  const trimmed = raw.trim();
  if (trimmed.startsWith("连接中断：")) {
    return `Disconnected: ${localizeBackendText(trimmed.slice("连接中断：".length), lang)}`;
  }
  if (BACKEND_EXACT_EN[trimmed]) {
    return BACKEND_EXACT_EN[trimmed];
  }
  if (trimmed.startsWith("中继 · ")) {
    const inner = trimmed.slice("中继 · ".length).trim();
    return `Relay · ${BACKEND_EXACT_EN[inner] ?? inner}`;
  }
  if (trimmed.startsWith("当前活跃 · ")) {
    return trimmed.replace("当前活跃 · ", "Active · ");
  }
  if (trimmed.startsWith("在线 · ")) {
    return trimmed.replace("在线 · ", "Online · ");
  }
  if (trimmed.startsWith("对端尚未启用此中继")) {
    return trimmed.replace("对端尚未启用此中继", "Peer has not enabled this relay");
  }
  if (trimmed.startsWith("对端尚未接入此中继")) {
    return trimmed.replace("对端尚未接入此中继", "Peer has not enabled this relay");
  }
  if (trimmed.startsWith("中继响应超时 · 可尝试切换")) {
    return trimmed.replace("中继响应超时 · 可尝试切换", "Relay timeout · try switching");
  }
  if (trimmed.startsWith("经中继节点 ")) {
    return trimmed.replace("经中继节点 ", "Via relay ");
  }
  if (trimmed.startsWith("QUIC 直连 · ")) {
    return trimmed.replace("QUIC 直连 · ", "QUIC Direct · ");
  }
  if (trimmed.startsWith("Tailscale · DERP 中继 (")) {
    return trimmed.replace("Tailscale · DERP 中继 (", "Tailscale · DERP relay (");
  }
  const punching = /^正在打洞（已 (\d+) 秒）$/.exec(trimmed);
  if (punching) {
    return `Hole punching (${punching[1]}s)`;
  }
  if (trimmed.startsWith("局域网内 UDP 直连 · ")) {
    return trimmed.replace("局域网内 UDP 直连 · ", "UDP direct on the LAN · ");
  }
  if (trimmed.startsWith("UDP 直连，走 Tailscale 网卡 · ")) {
    return trimmed.replace("UDP 直连，走 Tailscale 网卡 · ", "UDP direct over the Tailscale interface · ");
  }
  if (trimmed.startsWith("UDP 打洞成功 · ")) {
    return trimmed.replace("UDP 打洞成功 · ", "UDP hole punched · ");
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
