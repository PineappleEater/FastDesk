import assert from "node:assert/strict";
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const siteRoot = resolve(here, "..");
const distDir = resolve(siteRoot, "dist");
const desktopPkgPath = resolve(siteRoot, "../../apps/desktop/package.json");

const DEFAULT_ORIGIN = "https://fastdesk.pages.dev";
const siteOrigin = (process.env.VITE_SITE_ORIGIN || DEFAULT_ORIGIN).trim().replace(/\/+$/, "");
const appVersion = JSON.parse(readFileSync(desktopPkgPath, "utf8")).version;
const REPO_URL = "https://github.com/PineappleEater/FastDesk";
const RELEASES_LATEST = `${REPO_URL}/releases/latest`;
const TESTFLIGHT_URL = "https://testflight.apple.com/join/6UjqsMYy";

const esc = (s) =>
  String(s)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");

const jsonLdTag = (obj) =>
  `<script type="application/ld+json">${JSON.stringify(obj).replaceAll("</", "<\\/")}</script>`;

const replaceMeta = (html, pattern, replacement, label) => {
  assert.match(html, pattern, `Missing ${label} in template HTML`);
  return html.replace(pattern, replacement);
};

const prerenderWrapStyle =
  "max-width:960px;margin:0 auto;padding:48px 24px;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;line-height:1.65;color:#18181b;background:#fafafa;";

const homeJsonLd = {
  "@context": "https://schema.org",
  "@graph": [
    {
      "@type": "WebSite",
      name: "FastDesk",
      alternateName: "FastDesk 开源远程桌面",
      url: `${siteOrigin}/`,
      inLanguage: ["zh-CN", "en"],
    },
    {
      "@type": "SoftwareApplication",
      name: "FastDesk",
      alternateName: "FastDesk 开源远程桌面",
      applicationCategory: "UtilitiesApplication",
      operatingSystem: "Windows, macOS, iOS, iPadOS, Android",
      softwareVersion: appVersion,
      isAccessibleForFree: true,
      offers: {
        "@type": "Offer",
        price: "0",
        priceCurrency: "USD",
      },
      license: "https://www.gnu.org/licenses/gpl-3.0.html",
      url: `${siteOrigin}/`,
      downloadUrl: RELEASES_LATEST,
      codeRepository: REPO_URL,
      image: `${siteOrigin}/shots/social.jpg`,
      description:
        "FastDesk is a free, open-source remote desktop optimized for 4:4:4 10-bit high-bitrate video up to 200 Mbps and 144 Hz, weak-network resilience, end-to-end encryption without accounts, and phone/tablet touch control.",
      sameAs: [REPO_URL, TESTFLIGHT_URL],
    },
  ],
};

const homeBody = `<main style="${prerenderWrapStyle}">
  <header>
    <h1>FastDesk — 高画质开源远程桌面</h1>
    <p><strong>FastDesk</strong>（开源仓库 <code>PineappleEater/FastDesk</code>）是一款免费开源的跨平台远程桌面软件，针对高码率、高帧率画面、弱网连接与手机平板触控深度优化，无需注册账号，支持端到端加密直连。支持 Windows、macOS、iOS、iPadOS 与 Android。</p>
    <p lang="en"><strong>FastDesk</strong> is a free, open-source, cross-platform remote desktop built for high bitrates, high frame rates, weak networks, and phone/tablet control—end-to-end encrypted with no account required.</p>
  </header>
  <section aria-labelledby="fd-features">
    <h2 id="fd-features">核心特性 / Core Capabilities</h2>
    <ul>
      <li><strong>4:4:4 10-bit 全彩画质</strong>：最高 200 Mbps 码率、最高 144 Hz 刷新率，硬件编解码，直连低延迟，支持虚拟显示器与游戏相对鼠标模式。</li>
      <li><strong>弱网流畅与断线重连</strong>：前向纠错（FEC）、丢包重传与自适应码率；网络中断保留最后一帧并自动重连，备用线路无感切换。</li>
      <li><strong>专为手机与平板优化</strong>：直接触控、下方触控板与全屏触控板三种模式，横屏黑边滚轮与侧边键，远程麦克风接管，原生输入法与三指/四指系统手势。</li>
      <li><strong>隐私与开源</strong>：GPL-3.0 开源协议，零账号体系，端到端加密；中继仅转发密文，无法查看屏幕内容或文件。</li>
    </ul>
  </section>
  <section aria-labelledby="fd-downloads">
    <h2 id="fd-downloads">下载 / Downloads (v${esc(appVersion)})</h2>
    <ul>
      <li><a href="${RELEASES_LATEST}/download/FastDesk-macOS-arm64.dmg">macOS（Apple 芯片，已公证 DMG）</a></li>
      <li><a href="${RELEASES_LATEST}/download/FastDesk-Setup-x64.exe">Windows 10/11 64 位安装程序（EXE）</a></li>
      <li><a href="${RELEASES_LATEST}/download/FastDesk-Android-universal.apk">Android 8.0+ 手机与平板（APK）</a></li>
      <li><a href="${TESTFLIGHT_URL}">iPhone / iPad（Apple TestFlight 公开测试）</a> · <a href="${RELEASES_LATEST}/download/FastDesk-iOS.ipa">未签名 IPA</a></li>
    </ul>
  </section>
  <nav aria-label="站内导航 / Site links">
    <a href="/docs">使用文档 / Documentation</a> ·
    <a href="/privacy">隐私政策 / Privacy Policy</a> ·
    <a href="${REPO_URL}">GitHub 源代码 / Source Code</a>
  </nav>
</main>`;

const docsTitle = "使用文档 · FastDesk | Documentation";
const docsDesc =
  "FastDesk 开源远程桌面使用文档：安装配对、局域网与异地连接、4:4:4 10-bit 画质与虚拟显示器设置、手机触控模式与手势、文件传输与终端。";
const docsJsonLd = {
  "@context": "https://schema.org",
  "@type": "TechArticle",
  headline: "FastDesk 使用文档与指南 | Documentation",
  description: docsDesc,
  url: `${siteOrigin}/docs`,
  inLanguage: ["zh-CN", "en"],
  about: {
    "@type": "SoftwareApplication",
    name: "FastDesk",
    softwareVersion: appVersion,
    url: `${siteOrigin}/`,
  },
  publisher: {
    "@type": "Organization",
    name: "FastDesk",
    url: `${siteOrigin}/`,
  },
};
const docsBody = `<main style="${prerenderWrapStyle}">
  <h1>FastDesk 使用文档 · Documentation</h1>
  <p>涵盖 FastDesk（v${esc(appVersion)}）的安装、扫码配对、网络连接、画质与虚拟显示器配置、手机与平板触控操作、远程麦克风、文件传输、剪贴板与持久化终端说明。</p>
  <p lang="en">Guides for installing FastDesk, pairing devices via QR code, direct and relayed connections, 4:4:4 10-bit and virtual display tuning, mobile touch modes and gestures, remote microphone, file transfer, clipboard sync, and persistent terminal sessions.</p>
  <nav aria-label="站内导航">
    <a href="/">返回首页 / Home</a> ·
    <a href="/privacy">隐私政策 / Privacy Policy</a> ·
    <a href="${REPO_URL}">GitHub 源代码</a>
  </nav>
</main>`;

const privacyTitle = "隐私政策 · FastDesk | Privacy Policy";
const privacyDesc =
  "FastDesk 隐私政策：无需注册账号，不收集广告追踪或个人画像数据；远控会话与文件采用端到端加密，中继服务器无法解密屏幕画面。";
const privacyJsonLd = {
  "@context": "https://schema.org",
  "@type": "WebPage",
  name: "FastDesk 隐私政策 | Privacy Policy",
  description: privacyDesc,
  url: `${siteOrigin}/privacy`,
  inLanguage: ["zh-CN", "en"],
  isPartOf: {
    "@type": "WebSite",
    name: "FastDesk",
    url: `${siteOrigin}/`,
  },
};
const privacyBody = `<main style="${prerenderWrapStyle}">
  <h1>FastDesk 隐私政策 · Privacy Policy</h1>
  <p>FastDesk 无需注册账号，不包含广告追踪或用户行为分析 SDK。所有远控视频流、输入控制、剪贴板、文件与麦克风音频均采用端到端加密；中继服务仅转发密文，无法查看画面内容或密钥。</p>
  <p lang="en">FastDesk requires no account and contains no advertising trackers or analytics SDKs. Remote video streams, input, clipboard, file transfers, and microphone audio are end-to-end encrypted; relays forward ciphertext only and cannot inspect content.</p>
  <nav aria-label="站内导航">
    <a href="/">返回首页 / Home</a> ·
    <a href="/docs">使用文档 / Documentation</a> ·
    <a href="${REPO_URL}/issues">反馈与支持 / Support</a>
  </nav>
</main>`;

function buildPage(template, { url, title, description, ogTitle, ogDescription, jsonLd, rootHtml }) {
  let out = template;
  out = replaceMeta(out, /<title>[\s\S]*?<\/title>/, `<title>${esc(title)}</title>`, "title");
  out = replaceMeta(
    out,
    /<meta name="description" content="[^"]*"\s*\/?>/,
    `<meta name="description" content="${esc(description)}" />`,
    "meta description"
  );
  out = replaceMeta(
    out,
    /<link rel="canonical" href="[^"]*"\s*\/?>/,
    `<link rel="canonical" href="${esc(url)}" />`,
    "canonical link"
  );
  out = replaceMeta(
    out,
    /<meta property="og:url" content="[^"]*"\s*\/?>/,
    `<meta property="og:url" content="${esc(url)}" />`,
    "og:url"
  );
  out = replaceMeta(
    out,
    /<meta property="og:title" content="[^"]*"\s*\/?>/,
    `<meta property="og:title" content="${esc(ogTitle)}" />`,
    "og:title"
  );
  out = replaceMeta(
    out,
    /<meta property="og:description" content="[^"]*"\s*\/?>/,
    `<meta property="og:description" content="${esc(ogDescription)}" />`,
    "og:description"
  );
  out = out.replace("</head>", `  ${jsonLdTag(jsonLd)}\n</head>`);
  out = replaceMeta(
    out,
    /<div id="root"><\/div>/,
    `<div id="root">${rootHtml}</div>`,
    "root mount container"
  );
  return out;
}

const indexPath = resolve(distDir, "index.html");
assert.ok(existsSync(indexPath), `Expected built HTML at ${indexPath}`);
let baseTemplate = readFileSync(indexPath, "utf8");
if (siteOrigin !== DEFAULT_ORIGIN) {
  baseTemplate = baseTemplate.replaceAll(DEFAULT_ORIGIN, siteOrigin);
}

const homeHtml = buildPage(baseTemplate, {
  url: `${siteOrigin}/`,
  title: "FastDesk · 高画质开源远程桌面 | Open-Source Remote Desktop",
  description:
    "FastDesk 是一款免费开源远程桌面软件，针对 4:4:4 10-bit 高码率高帧率画面、弱网自动重连与手机平板触控深度优化，支持 Windows、macOS、iOS、iPadOS 和 Android，无需注册账号。Free open-source remote desktop with end-to-end encryption.",
  ogTitle: "FastDesk · 高画质开源远程桌面 | Open-Source Remote Desktop",
  ogDescription:
    "免费开源远程桌面：4:4:4 10-bit、最高 144 Hz 与 200 Mbps、弱网流畅、端到端加密且无需账号。Free open-source remote desktop for Windows, macOS, iOS, iPadOS and Android.",
  jsonLd: homeJsonLd,
  rootHtml: homeBody,
});

const docsHtml = buildPage(baseTemplate, {
  url: `${siteOrigin}/docs`,
  title: docsTitle,
  description: docsDesc,
  ogTitle: docsTitle,
  ogDescription: docsDesc,
  jsonLd: docsJsonLd,
  rootHtml: docsBody,
});

const privacyHtml = buildPage(baseTemplate, {
  url: `${siteOrigin}/privacy`,
  title: privacyTitle,
  description: privacyDesc,
  ogTitle: privacyTitle,
  ogDescription: privacyDesc,
  jsonLd: privacyJsonLd,
  rootHtml: privacyBody,
});

writeFileSync(indexPath, homeHtml, "utf8");
writeFileSync(resolve(distDir, "docs.html"), docsHtml, "utf8");
writeFileSync(resolve(distDir, "privacy.html"), privacyHtml, "utf8");

if (siteOrigin !== DEFAULT_ORIGIN) {
  for (const name of ["robots.txt", "sitemap.xml"]) {
    const p = resolve(distDir, name);
    assert.ok(existsSync(p), `Missing ${p}`);
    writeFileSync(p, readFileSync(p, "utf8").replaceAll(DEFAULT_ORIGIN, siteOrigin), "utf8");
  }
}

// Verify generated outputs before succeeding the build.
for (const [label, file, expectedUrl] of [
  ["home", indexPath, `${siteOrigin}/`],
  ["docs", resolve(distDir, "docs.html"), `${siteOrigin}/docs`],
  ["privacy", resolve(distDir, "privacy.html"), `${siteOrigin}/privacy`],
]) {
  const html = readFileSync(file, "utf8");
  assert.ok(html.includes(`<link rel="canonical" href="${expectedUrl}"`), `${label} canonical mismatch`);
  const m = html.match(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/);
  assert.ok(m, `${label} missing JSON-LD`);
  JSON.parse(m[1].replaceAll("<\\/", "</"));
  assert.ok(!html.includes('<div id="root"></div>'), `${label} root is empty`);
}

console.log(`prerender-seo: generated dist/{index,docs,privacy}.html for ${siteOrigin} (v${appVersion})`);
