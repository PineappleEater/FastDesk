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

export function Navbar({ theme, onToggleTheme, detectedOs, downloadHref }: NavbarProps) {
  return (
    <header className="site-nav">
      <div className="site-nav-inner">
        <a href="#top" className="brand-link">
          <span className="brand-mark mono">F</span>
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
