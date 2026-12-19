#!/usr/bin/env node
// Counts visual drift in the desktop UI so a change can be checked against
// docs/DESIGN.md. Usage: node scripts/style-audit.mjs [--json] [--src <dir>]
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, dirname, basename } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const srcArg = args.indexOf("--src");
const SRC = srcArg >= 0 ? args[srcArg + 1] : join(dirname(fileURLToPath(import.meta.url)), "..", "src");
const css = readFileSync(join(SRC, "styles.css"), "utf8");

// theme.ts defines the user-selectable presets and FastDeskLogo.tsx is the
// brand mark; both are allowed to hold literal colors.
const TOKEN_SOURCES = new Set(["theme.ts", "FastDeskLogo.tsx"]);
function sourceFiles(dir) {
  const out = [];
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) out.push(...sourceFiles(p));
    else if (/\.(tsx|ts)$/.test(name) && !TOKEN_SOURCES.has(basename(p))) out.push(p);
  }
  return out;
}
const tsx = sourceFiles(SRC).map((p) => readFileSync(p, "utf8")).join("\n");

// Rule blocks, skipping the token blocks (:root and :root[data-theme=...]).
const TOKEN_SEL = /^(:root(\[data-theme="(light|dark)"\])?)(\s*,\s*:root(\[data-theme="(light|dark)"\])?)*$/;
const blocks = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)]
  .map((m) => ({ sel: m[1].replace(/\/\*[\s\S]*?\*\//g, "").replace(/\s+/g, " ").trim(), body: m[2] }))
  .filter((b) => !TOKEN_SEL.test(b.sel) && !/^(from|to|[\d.]+%)(\s*,\s*(from|to|[\d.]+%))*$/.test(b.sel));
const rules = blocks.map((b) => b.body).join("\n");

const declsIn = (list, prop) =>
  list.flatMap((b) =>
    [...b.body.matchAll(new RegExp(`(?:^|[;{\\s])${prop}\\s*:\\s*([^;}]+)`, "g"))].map((m) => m[1].trim()),
  );
const decls = (prop) => declsIn(blocks, prop);

const COLOR = /#[0-9a-fA-F]{3,8}\b|rgba?\([^)]*\)|hsla?\([^)]*\)/g;
const norm = (c) => c.toLowerCase().replace(/\s+/g, "");
const literalColors = new Set([...rules.matchAll(COLOR)].map((m) => norm(m[0])));
const tsxColors = new Set(
  [...tsx.matchAll(/["'`](#[0-9a-fA-F]{3,8}|rgba?\([^)]*\))["'`]/g)].map((m) => norm(m[1])),
);

const uniq = (arr) => [...new Set(arr)];
// Text inside SVG diagrams is sized in the diagram's own units.
const SVG_TEXT = /\.fd-c-(node-title|node-sub|lane-txt)\b/;
const fontSizes = uniq(declsIn(blocks.filter((b) => !SVG_TEXT.test(b.sel)), "font-size"));
const fontWeights = uniq(decls("font-weight"));
const inlineSizes = uniq([...tsx.matchAll(/fontSize:\s*([^,}\n]+)/g)].map((m) => m[1].trim()));
const inlineWeights = uniq([...tsx.matchAll(/fontWeight:\s*([^,}\n]+)/g)].map((m) => m[1].trim()));

const SPACING_PROPS = ["padding", "margin", "gap", "row-gap", "column-gap",
  "padding-top", "padding-bottom", "padding-left", "padding-right",
  "margin-top", "margin-bottom", "margin-left", "margin-right"];
const SPACING_SCALE = new Set([0, 1, 2, 4, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 40, 48, 56, 64]);
const spacingPx = uniq(
  SPACING_PROPS.flatMap((p) => decls(p))
    .flatMap((v) => [...v.matchAll(/(-?\d+(?:\.\d+)?)px/g)].map((m) => Math.abs(Number(m[1])))),
).sort((a, b) => a - b);
const inlineSpacing = uniq(
  [...tsx.matchAll(/\b(gap|padding|margin(?:Top|Bottom|Left|Right)?|padding(?:Top|Bottom|Left|Right)?):\s*("[^"]*"|\d+(?:\.\d+)?)/g)]
    .flatMap((m) => [...m[2].matchAll(/(\d+(?:\.\d+)?)/g)].map((n) => Number(n[1]))),
);
const offGrid = uniq([...spacingPx, ...inlineSpacing].filter((v) => !SPACING_SCALE.has(v))).sort((a, b) => a - b);

const count = (re) => (rules.match(re) || []).length;
const motion = blocks.filter((b) => /:hover|:active/.test(b.sel) && /transform\s*:[^;]*(scale|translate)/.test(b.body)).length;
const radii = decls("border-radius");

const report = {
  "literal colors (rules)": literalColors.size,
  "literal colors (tsx)": tsxColors.size,
  "font sizes": fontSizes.length,
  "font sizes inline": inlineSizes.length,
  "font weights": fontWeights.length,
  "font weights inline": inlineWeights.length,
  "spacing off scale": offGrid.length,
  "pill/circle radii": radii.filter((v) => /999|50%|100px/.test(v)).length,
  "backdrop-filter": decls("backdrop-filter").filter((v) => v !== "none").length,
  "box-shadow": decls("box-shadow").filter((v) => v !== "none").length,
  "inset highlights": count(/inset\s+0\s+(0\.5|1)px\s+0/g),
  "text-shadow": decls("text-shadow").filter((v) => v !== "none").length,
  "gradients": count(/(linear|radial|conic)-gradient\(/g),
  "hover lift/press scale": motion,
  "transitions": decls("transition").length,
  "animations": decls("animation").filter((v) => v !== "none").length,
  "letter-spacing": decls("letter-spacing").filter((v) => !/^(0|normal)$/.test(v)).length,
  "monospace uses (tsx)": (tsx.match(/\bfd-mono\b|\bmono\b(?=[ "`])/g) || []).length,
};

if (args.includes("--json")) {
  console.log(JSON.stringify({ report, fontSizes, fontWeights, inlineSizes, inlineWeights, offGrid }, null, 2));
} else {
  for (const [k, v] of Object.entries(report)) console.log(`${k.padEnd(26)} ${v}`);
  console.log(`\nfont sizes: ${fontSizes.join(", ")}`);
  console.log(`font sizes inline: ${inlineSizes.join(", ")}`);
  console.log(`font weights: ${fontWeights.join(", ")}`);
  console.log(`spacing off scale (px): ${offGrid.join(", ")}`);
}
