import type { Lang } from "./i18n";

export type PlatformKind = "mac" | "windows" | "android" | "ios";

const RELEASES = "https://github.com/PineappleEater/FastDesk/releases/latest/download";
export const REPO = "https://github.com/PineappleEater/FastDesk";

export interface DownloadItem {
  id: PlatformKind;
  url: string;
  file: string;
  name: string;
  button: Record<Lang, string>;
  needs: Record<Lang, string>;
  note: Record<Lang, string>;
}

export const DOWNLOADS: DownloadItem[] = [
  {
    id: "mac",
    url: `${RELEASES}/FastDesk-macOS-arm64.dmg`,
    file: "DMG",
    name: "macOS",
    button: { zh: "下载 macOS 版", en: "Download for macOS" },
    needs: { zh: "macOS 13 及以上，Apple 芯片", en: "macOS 13 or later, Apple silicon" },
    note: {
      zh: "应用还没有经过 Apple 公证。第一次打开时，在“系统设置 → 隐私与安全性”里允许它。",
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
      zh: "安装程序会一起装好被控服务和虚拟显示器。",
      en: "The installer also sets up the host service and the virtual display.",
    },
  },
  {
    id: "ios",
    url: `${RELEASES}/FastDesk-iOS.ipa`,
    file: "IPA",
    name: "iPhone / iPad",
    button: { zh: "下载 iPhone / iPad 版", en: "Download for iPhone and iPad" },
    needs: { zh: "iOS 或 iPadOS 16 及以上", en: "iOS or iPadOS 16 or later" },
    note: {
      zh: "还没有上架 App Store。安装包未签名，用 AltStore、SideStore 或 Sideloadly 和你的 Apple ID 安装。",
      en: "Not on the App Store yet. The file is unsigned: install it with AltStore, SideStore or Sideloadly and your Apple ID.",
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
      zh: "手机和平板通用。之后在应用里就能更新。",
      en: "For phones and tablets. Later versions install from within the app.",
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
