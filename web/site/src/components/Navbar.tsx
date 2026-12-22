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
  return <img src="/logo-mark.svg" width={size} height={size} alt="" style={{ display: "block", flexShrink: 0 }} />;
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
