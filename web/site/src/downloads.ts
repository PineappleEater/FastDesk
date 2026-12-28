import type { Lang } from "./i18n";

export type PlatformKind = "mac" | "windows" | "android" | "ios";

const RELEASES = "https://github.com/PineappleEater/FastDesk/releases/latest/download";
export const REPO = "https://github.com/PineappleEater/FastDesk";

// Set to the real Apple TestFlight Public Link (`https://testflight.apple.com/join/<code>`)
// once Beta App Review approves external testing. Leave empty until live so the site never
// publishes a broken or fabricated URL.
const RAW_TESTFLIGHT_URL = (import.meta.env.VITE_IOS_TESTFLIGHT_URL ?? "").trim();
export const IOS_TESTFLIGHT_URL = /^https:\/\/testflight\.apple\.com\/join\/[A-Za-z0-9_-]+$/.test(RAW_TESTFLIGHT_URL)
  ? RAW_TESTFLIGHT_URL
  : "";

export interface DownloadItem {
  id: PlatformKind;
  url: string;
  file: string;
  name: string;
  button: Record<Lang, string>;
  actionLabel?: Record<Lang, string>;
  external?: boolean;
  pending?: boolean;
  secondary?: {
    url: string;
    label: Record<Lang, string>;
  };
  needs: Record<Lang, string>;
  note: Record<Lang, string>;
}

const IOS_IPA_URL = `${RELEASES}/FastDesk-iOS.ipa`;
const IOS_TESTFLIGHT_LIVE = IOS_TESTFLIGHT_URL.length > 0;

export const DOWNLOADS: DownloadItem[] = [
  {
    id: "mac",
    url: `${RELEASES}/FastDesk-macOS-arm64.dmg`,
    file: "DMG",
    name: "macOS",
    button: { zh: "下载 macOS 版", en: "Download for macOS" },
    needs: { zh: "macOS 13 及以上，Apple 芯片", en: "macOS 13 or later, Apple silicon" },
    note: {
      zh: "尚未经过 Apple 公证，首次打开时请在“系统设置 → 隐私与安全性”中选择允许。",
      en: "Not notarized by Apple yet. On first launch, allow it in System Settings → Privacy & Security.",
    },
  },
  {
    id: "windows",
    url: `${RELEASES}/FastDesk-Setup-x64.exe`,
    file: "EXE",
    name: "Windows",
    button: { zh: "下载 Windows 版", en: "Download for Windows" },
    needs: { zh: "Windows 10 或 11，64 位", en: "Windows 10 or 11, 64-bit" },
    note: {
      zh: "安装程序已包含被控服务与虚拟显示器。",
      en: "Includes the host service and the virtual display.",
    },
  },
  {
    id: "ios",
    url: IOS_TESTFLIGHT_LIVE ? IOS_TESTFLIGHT_URL : "/#downloads",
    file: "TestFlight",
    name: "iPhone / iPad",
    button: IOS_TESTFLIGHT_LIVE
      ? { zh: "通过 TestFlight 下载 iPhone / iPad 版", en: "Get on TestFlight for iPhone and iPad" }
      : { zh: "查看 iPhone / iPad 下载方式", en: "See iPhone and iPad download options" },
    actionLabel: IOS_TESTFLIGHT_LIVE
      ? { zh: "前往 TestFlight", en: "Open TestFlight" }
      : { zh: "TestFlight 待开放", en: "TestFlight soon" },
    external: IOS_TESTFLIGHT_LIVE,
    pending: !IOS_TESTFLIGHT_LIVE,
    secondary: {
      url: IOS_IPA_URL,
      label: IOS_TESTFLIGHT_LIVE
        ? { zh: "或下载未签名 IPA", en: "Or download unsigned IPA" }
        : { zh: "下载未签名 IPA", en: "Download unsigned IPA" },
    },
    needs: { zh: "iOS 或 iPadOS 16 及以上", en: "iOS or iPadOS 16 or later" },
    note: IOS_TESTFLIGHT_LIVE
      ? {
          zh: "通过 Apple TestFlight 公开测试直接安装，无需侧载。",
          en: "Install directly via Apple TestFlight public beta, no sideloading required.",
        }
      : {
          zh: "TestFlight 公开测试链接待审核开放；开放前可先下载未签名 IPA，通过 AltStore、SideStore 或 Sideloadly 安装。",
          en: "Public TestFlight link is pending review. Until it opens, install the unsigned IPA with AltStore, SideStore or Sideloadly.",
        },
  },
  {
    id: "android",
    url: `${RELEASES}/FastDesk-Android-universal.apk`,
    file: "APK",
    name: "Android",
    button: { zh: "下载安卓版", en: "Download for Android" },
    needs: { zh: "Android 8.0 及以上", en: "Android 8.0 or later" },
    note: {
      zh: "适用于手机与平板，后续版本可在应用内更新。",
      en: "For phones and tablets. Updates install from within the app.",
    },
  },
];

export function detectVisitorOs(): PlatformKind {
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes("iphone") || ua.includes("ipad")) return "ios";
  // iPadOS asks for desktop pages and calls itself a Mac.
  if (ua.includes("macintosh") && navigator.maxTouchPoints > 1) return "ios";
  if (ua.includes("android")) return "android";
  if (ua.includes("windows")) return "windows";
  return "mac";
}
