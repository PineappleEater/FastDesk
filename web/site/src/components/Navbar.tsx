import { Moon, Sun } from "lucide-react";
import { useEffect, useState } from "react";
import { DOWNLOADS, REPO, type PlatformKind } from "../downloads";
import { COPY, type Lang } from "../i18n";

export type SitePage = "home" | "docs" | "privacy";

interface NavbarProps {
  theme: "light" | "dark";
  onToggleTheme: () => void;
  lang: Lang;
  onToggleLang: () => void;
  os: PlatformKind;
  activePage: SitePage;
  onNavigate: (page: SitePage, hash?: string) => void;
}

export function Navbar({ theme, onToggleTheme, lang, onToggleLang, os, activePage, onNavigate }: NavbarProps) {
  const nav = COPY[lang].nav;
  const mine = DOWNLOADS.find((d) => d.id === os) ?? DOWNLOADS[0];
  const go = (page: SitePage, hash?: string) => (e: React.MouseEvent) => {
    e.preventDefault();
    onNavigate(page, hash);
  };
  const themeLabel = theme === "light" ? nav.themeToDark : nav.themeToLight;

  // Over the opening picture the bar has no background of its own.
  const [atTop, setAtTop] = useState(true);
  useEffect(() => {
    const check = () => setAtTop(scrollY < 40);
    check();
    addEventListener("scroll", check, { passive: true });
    return () => removeEventListener("scroll", check);
  }, []);

  return (
    <header className={`site-nav ${atTop && activePage === "home" ? "at-top" : ""}`}>
      <div className="wrap site-nav-row">
        <a href="/" className="brand" onClick={go("home")}>
          <img src="/logo-mark.svg" width={28} height={28} alt="" />
          FastDesk
        </a>
        <nav aria-label={nav.menu}>
          <a href="/#quality" onClick={go("home", "quality")}>{nav.quality}</a>
          <a href="/#weak" onClick={go("home", "weak")}>{nav.weak}</a>
          <a href="/#phone" onClick={go("home", "phone")}>{nav.phone}</a>
          <a href="/#look" onClick={go("home", "look")}>{nav.look}</a>
          <a href="/#more" onClick={go("home", "more")}>{nav.more}</a>
          <a href="/docs" aria-current={activePage === "docs" ? "page" : undefined} onClick={go("docs")}>{nav.docs}</a>
          <a href={REPO} target="_blank" rel="noreferrer">GitHub</a>
        </nav>
        <div className="site-nav-tools">
          <button type="button" onClick={onToggleLang} aria-label={nav.language}>{lang === "zh" ? "EN" : "中文"}</button>
          <button type="button" onClick={onToggleTheme} aria-label={themeLabel} title={themeLabel}>
            {theme === "light" ? <Moon size={17} /> : <Sun size={17} />}
          </button>
          {mine.pending ? (
            <a className="button" href="/#downloads" onClick={go("home", "downloads")} aria-label={mine.button[lang]}>
              {nav.downloads}
            </a>
          ) : (
            <a
              className="button"
              href={mine.url}
              target={mine.external ? "_blank" : undefined}
              rel={mine.external ? "noreferrer" : undefined}
              aria-label={mine.button[lang]}
            >
              {nav.downloads}
            </a>
          )}
        </div>
      </div>
    </header>
  );
}
