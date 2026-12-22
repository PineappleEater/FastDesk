import { Download, Github, Moon, Sun } from "lucide-react";
import { COPY, type Lang } from "../i18n";

export type PlatformKind = "mac" | "windows" | "android" | "ios";
export type SitePage = "home" | "docs" | "privacy";

interface NavbarProps {
  theme: "light" | "dark";
  onToggleTheme: () => void;
  lang: Lang;
  onToggleLang: () => void;
  detectedOs: PlatformKind;
  downloadHref: string;
  activePage: SitePage;
  onNavigate: (page: SitePage, hash?: string) => void;
}

export function detectVisitorOs(): PlatformKind {
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes("iphone") || ua.includes("ipad")) return "ios";
  if (ua.includes("android")) return "android";
  if (ua.includes("windows")) return "windows";
  return "mac";
}

export function primaryDownloadLabel(os: PlatformKind, lang: Lang): string {
  const nav = COPY[lang].nav;
  switch (os) {
    case "windows":
      return nav.downloadWin;
    case "android":
      return nav.downloadAndroid;
    case "ios":
      return nav.downloadIos;
    default:
      return nav.downloadMac;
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

export function Navbar({
  theme,
  onToggleTheme,
  lang,
  onToggleLang,
  detectedOs,
  downloadHref,
  activePage,
  onNavigate,
}: NavbarProps) {
  const nav = COPY[lang].nav;

  function goSection(e: React.MouseEvent<HTMLAnchorElement>, hash?: string) {
    e.preventDefault();
    onNavigate("home", hash);
  }

  return (
    <header className="site-nav">
      <div className="site-nav-pill">
        <a
          href="/#top"
          className="brand-link"
          onClick={(e) => {
            if (activePage !== "home") {
              e.preventDefault();
              onNavigate("home");
            }
          }}
        >
          <FastDeskMark size={21} />
          <span>FastDesk</span>
        </a>

        <nav className="nav-links" aria-label={lang === "zh" ? "主导航" : "Primary Navigation"}>
          <a href="/#demo" onClick={(e) => goSection(e, "demo")}>{nav.demo}</a>
          <a href="/#mobile" onClick={(e) => goSection(e, "mobile")}>{nav.mobile}</a>
          <a href="/#chroma" onClick={(e) => goSection(e, "chroma")}>{nav.chroma}</a>
          <a href="/#advantages" onClick={(e) => goSection(e, "advantages")}>{nav.advantages}</a>
          <a href="/#downloads" onClick={(e) => goSection(e, "downloads")}>{nav.downloads}</a>
          <a
            href="/docs"
            className={activePage === "docs" ? "active" : ""}
            onClick={(e) => {
              e.preventDefault();
              onNavigate("docs");
            }}
          >
            {nav.docs}
          </a>
        </nav>

        <div className="nav-actions">
          <button
            type="button"
            className="lang-toggle-btn"
            onClick={onToggleLang}
            title={lang === "zh" ? nav.toggleToEnTitle : nav.toggleToZhTitle}
            aria-label={lang === "zh" ? "Switch to English" : "切换为中文"}
          >
            {lang === "zh" ? "English" : "中文"}
          </button>
          <button
            type="button"
            className="icon-square-btn"
            onClick={onToggleTheme}
            title={theme === "light" ? nav.themeToDark : nav.themeToLight}
            aria-label={theme === "light" ? nav.themeToDark : nav.themeToLight}
          >
            {theme === "light" ? <Moon size={14} /> : <Sun size={14} />}
          </button>
          <a
            className="icon-square-btn"
            href="https://github.com/PineappleEater/FastDesk"
            target="_blank"
            rel="noreferrer"
            title={nav.githubTitle}
            aria-label="GitHub Repository"
          >
            <Github size={14} />
          </a>
          <a className="nav-cta-btn" href={downloadHref} aria-label={primaryDownloadLabel(detectedOs, lang)}>
            <Download size={13} />
            <span>{primaryDownloadLabel(detectedOs, lang)}</span>
          </a>
        </div>
      </div>
    </header>
  );
}
