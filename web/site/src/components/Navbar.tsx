import { Download, Github, Moon, Sun } from "lucide-react";

export type PlatformKind = "mac" | "windows" | "android" | "ios";

interface NavbarProps {
  theme: "light" | "dark";
  onToggleTheme: () => void;
  detectedOs: PlatformKind;
  downloadHref: string;
}

export function detectVisitorOs(): PlatformKind {
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes("iphone") || ua.includes("ipad")) return "ios";
  if (ua.includes("android")) return "android";
  if (ua.includes("windows")) return "windows";
  return "mac";
}

export function primaryDownloadLabel(os: PlatformKind): string {
  switch (os) {
    case "windows":
      return "下载 Windows 版";
    case "android":
      return "下载 Android";
    case "ios":
      return "下载 iOS";
    default:
      return "下载 macOS 版";
  }
}

export function FastDeskMark({ size = 24 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 512 512"
      fill="none"
      aria-hidden="true"
      style={{ display: "block", flexShrink: 0 }}
    >
      <defs>
        <linearGradient id="navFdA" x1="185" y1="60" x2="320" y2="435" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#2563EB" />
          <stop offset="100%" stopColor="#1D4ED8" />
        </linearGradient>
        <linearGradient id="navFdB" x1="56" y1="320" x2="452" y2="210" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#38BDF8" />
          <stop offset="100%" stopColor="#0284C7" />
        </linearGradient>
        <linearGradient id="navFdO" x1="180" y1="190" x2="340" y2="340" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#1E3A8A" />
          <stop offset="100%" stopColor="#0369A1" />
        </linearGradient>
        <path
          id="navPlaneA"
          d="M 196 64 L 336 130 Q 352 138 349 156 L 304 416 Q 301 434 283 438 L 204 452 Q 184 455 184 435 L 176 80 Q 176 58 196 64 Z"
        />
        <path
          id="navPlaneB"
          d="M 66 244 L 430 184 Q 450 181 452 201 L 456 266 Q 457 284 439 290 L 152 384 Q 132 390 122 372 L 54 270 Q 44 248 66 244 Z"
        />
        <clipPath id="navClipA">
          <use href="#navPlaneA" />
        </clipPath>
      </defs>
      <use href="#navPlaneA" fill="url(#navFdA)" />
      <use href="#navPlaneB" fill="url(#navFdB)" />
      <g clipPath="url(#navClipA)">
        <use href="#navPlaneB" fill="url(#navFdO)" />
      </g>
    </svg>
  );
}

export function Navbar({ theme, onToggleTheme, detectedOs, downloadHref }: NavbarProps) {
  return (
    <header className="site-nav">
      <div className="site-nav-inner">
        <a href="#top" className="brand-link">
          <FastDeskMark size={24} />
          <span>FastDesk</span>
        </a>

        <nav className="nav-links" aria-label="Primary Navigation">
          <a href="#demo">交互演示</a>
          <a href="#chroma">画质对比</a>
          <a href="#topology">寻径方式</a>
          <a href="#bidirectional">双向互控</a>
          <a href="#security">安全与自建</a>
          <a href="#downloads">下载</a>
        </nav>

        <div className="nav-actions">
          <button
            className="icon-square-btn"
            onClick={onToggleTheme}
            title={theme === "light" ? "切换到深色模式" : "切换到浅色模式"}
            aria-label="切换主题"
          >
            {theme === "light" ? <Moon size={14} /> : <Sun size={14} />}
          </button>
          <a
            className="icon-square-btn"
            href="https://github.com/PineappleEater/FastDesk"
            target="_blank"
            rel="noreferrer"
            title="GitHub 仓库"
            aria-label="GitHub Repository"
          >
            <Github size={14} />
          </a>
          <a className="nav-cta-btn" href={downloadHref}>
            <Download size={13} />
            <span>{primaryDownloadLabel(detectedOs)}</span>
          </a>
        </div>
      </div>
    </header>
  );
}
