import { useCallback, useEffect, useState } from "react";
import { flushSync } from "react-dom";
import { DocPage } from "./components/DocPage";
import { Home } from "./components/Home";
import { Navbar, type SitePage } from "./components/Navbar";
import { detectVisitorOs, type PlatformKind } from "./downloads";
import { COPY, type Lang } from "./i18n";
import { DOCS } from "./docsContent";
import { privacyDoc } from "./privacyDoc";

/** Fades between themes and pages where the browser can. */
function runViewTransition(update: () => void) {
  if (!document.startViewTransition || window.matchMedia("(prefers-reduced-motion: reduce)").matches) update();
  else document.startViewTransition(() => flushSync(update));
}

function detectInitialLang(): Lang {
  // Links such as /?lang=en from the READMEs open the matching language.
  const asked = new URLSearchParams(window.location.search).get("lang")?.toLowerCase();
  if (asked?.startsWith("zh")) return "zh";
  if (asked?.startsWith("en")) return "en";
  try {
    const saved = localStorage.getItem("fastdesk_lang");
    if (saved === "zh" || saved === "en") return saved;
  } catch {}
  return navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en";
}

type Theme = "light" | "dark";

function detectInitialTheme(): Theme {
  try {
    const saved = localStorage.getItem("fastdesk_site_theme");
    if (saved === "light" || saved === "dark") return saved;
  } catch {}
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

function readPageFromLocation(): SitePage {
  const path = window.location.pathname;
  if (path.startsWith("/docs")) return "docs";
  if (path.startsWith("/privacy")) return "privacy";
  return "home";
}

export default function App() {
  const [theme, setTheme] = useState<Theme>(() => detectInitialTheme());
  const [lang, setLang] = useState<Lang>(() => detectInitialLang());
  const [detectedOs] = useState<PlatformKind>(() => detectVisitorOs());
  const [page, setPage] = useState<SitePage>(() => readPageFromLocation());

  const copy = COPY[lang];

  function toggleTheme() {
    const next = theme === "light" ? "dark" : "light";
    try {
      localStorage.setItem("fastdesk_site_theme", next);
    } catch {}
    runViewTransition(() => setTheme(next));
  }

  function toggleLang() {
    // Drop ?lang= so a reload keeps the visitor's own choice.
    const url = new URL(window.location.href);
    if (url.searchParams.has("lang")) {
      url.searchParams.delete("lang");
      window.history.replaceState(window.history.state, "", url);
    }
    setLang((l) => (l === "zh" ? "en" : "zh"));
  }

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
    document.title = page === "privacy" ? copy.privacy.pageTitle : page === "docs" ? `${DOCS[lang].title} · FastDesk` : copy.pageTitle;
    document.querySelector('meta[name="description"]')?.setAttribute("content", copy.pageDescription);
    const canonicalPath = page === "privacy" ? "/privacy" : page === "docs" ? "/docs" : "/";
    const canonicalUrl = `${window.location.origin}${canonicalPath}`;
    document.querySelector('link[rel="canonical"]')?.setAttribute("href", canonicalUrl);
    document.querySelector('meta[property="og:url"]')?.setAttribute("content", canonicalUrl);
    try {
      localStorage.setItem("fastdesk_lang", lang);
    } catch {}
  }, [lang, page, copy.pageTitle, copy.pageDescription, copy.privacy.pageTitle]);

  useEffect(() => {
    const onPopState = () => {
      runViewTransition(() => setPage(readPageFromLocation()));
    };
    window.addEventListener("popstate", onPopState);
    return () => window.removeEventListener("popstate", onPopState);
  }, []);

  // The page renders after the browser has looked for the anchor, so links such
  // as /#downloads need one more scroll.
  useEffect(() => {
    const id = window.location.hash.slice(1);
    if (id) document.getElementById(id)?.scrollIntoView({ behavior: "instant", block: "start" });
  }, []);

  const navigateTo = useCallback((targetPage: SitePage, hash?: string) => {
    const cleanHash = hash ? hash.replace(/^#/, "") : "";
    const basePath =
      targetPage === "docs" ? "/docs" : targetPage === "privacy" ? "/privacy" : "/";
    const nextUrl = `${basePath}${cleanHash ? `#${cleanHash}` : ""}`;
    window.history.pushState(null, "", nextUrl);
    const applyRoute = () => {
      setPage(targetPage);
    };
    if (cleanHash && targetPage === page) {
      document.getElementById(cleanHash)?.scrollIntoView({ behavior: "smooth", block: "start" });
      return;
    }
    runViewTransition(applyRoute);
    window.setTimeout(() => {
      if (cleanHash) {
        document.getElementById(cleanHash)?.scrollIntoView({ behavior: "smooth", block: "start" });
      } else {
        window.scrollTo({ top: 0, behavior: "instant" });
      }
    }, 35);
  }, [page]);

  return (
    <>
      <Navbar
        theme={theme}
        onToggleTheme={toggleTheme}
        lang={lang}
        onToggleLang={toggleLang}
        os={detectedOs}
        activePage={page}
        onNavigate={navigateTo}
      />
      <main>
        {page === "docs" ? (
          <DocPage key="docs" doc={DOCS[lang]} />
        ) : page === "privacy" ? (
          <DocPage key="privacy" doc={privacyDoc(lang)} />
        ) : (
          <Home lang={lang} theme={theme} os={detectedOs} onOpenDocs={(hash) => navigateTo("docs", hash)} />
        )}
      </main>
      <footer className="site-footer">
        <div className="wrap site-footer-inner">
          <div>
            <b>FastDesk</b>
            <p>{copy.footer.tagline}</p>
          </div>
          {copy.footer.columns.map((column) => (
            <nav key={column.title} aria-label={column.title}>
              <b>{column.title}</b>
              {column.links.map(([name, to]) => to.startsWith("/") ? (
                <a key={name} href={to} onClick={(e) => { e.preventDefault(); const [path, hash] = to.split("#"); navigateTo(path === "/docs" ? "docs" : path === "/privacy" ? "privacy" : "home", hash); }}>{name}</a>
              ) : <a key={name} href={to} target="_blank" rel="noreferrer">{name}</a>)}
            </nav>
          ))}
          <p className="site-footer-end"><span>{copy.footer.left}</span><span>{copy.footer.credits.map((c) => typeof c === "string" ? c : <a key={c[1]} href={c[1]} target="_blank" rel="noreferrer">{c[0]}</a>)}</span></p>
        </div>
      </footer>
    </>
  );
}
