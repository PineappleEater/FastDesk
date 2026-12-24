import "./mock";
import "@app/main";

/* Opens Settings → Appearance, and keeps the visitor to the parts that work without a real computer behind them. */
const named = (...names: string[]) => [...document.querySelectorAll<HTMLElement>("button, [role=button], [role=tab]")].find((b) => names.includes(b.innerText.trim()));
const usable = (el: Element) => el.closest(".fd-drawer") || el.closest("button, [role=button]") === named("设置", "Settings");
for (const kind of ["pointerdown", "mousedown", "click", "dblclick", "contextmenu"])
  document.addEventListener(kind, (e) => {
    if (e.isTrusted && !usable(e.target as Element)) { e.preventDefault(); e.stopImmediatePropagation(); }
  }, true);

const tries = setInterval(() => {
  if (!document.querySelector(".fd-drawer-mask.open")) return named("设置", "Settings")?.click();
  const tab = named("外观", "Appearance");
  if (!tab) return;
  tab.click();
  clearInterval(tries);
  setTimeout(() => parent.postMessage("fastdesk-app-ready", location.origin), 350);
}, 120);
