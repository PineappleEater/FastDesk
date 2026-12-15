import { ChevronDown, LoaderCircle } from "lucide-react";
import { useI18n } from "../i18n";
import type { RemoteDisplayInfo } from "../types";
import LiquidTabs from "./LiquidTabs";

const DIRECT_TABS = 4;

interface Props {
  displays: RemoteDisplayInfo[];
  activeId: string;
  switchingId: string | null;
  disabled: boolean;
  isMac: boolean;
  shortcutsEnabled: boolean;
  onSelect: (id: string) => void;
  onPickerInteraction?: (active: boolean) => void;
}

// The native select can open outside the 38px WebView without expanding
// the overlay over the remote desktop or creating a second control center.
export default function DisplaySwitcher({
  displays, activeId, switchingId, disabled, isMac, shortcutsEnabled, onSelect, onPickerInteraction,
}: Props) {
  const { tr, loc } = useI18n();
  const activeIndex = displays.findIndex((d) => d.id === activeId);
  const pendingIndex = displays.findIndex((d) => d.id === switchingId);
  const busy = switchingId !== null;
  const label = tr("切换远端显示器", "Switch remote display");
  const items = displays.map((d, index) => {
    const num = index + 1;
    const name = loc(d.name).trim();
    const type = d.is_virtual ? tr("虚拟屏", "Virtual display") : tr("屏", "Display");
    const shortLabel = d.is_virtual ? tr(`虚${num}`, `V${num}`) : tr(`屏${num}`, `D${num}`);
    const isPending = d.id === switchingId;
    const title = [
      `${type} ${num}`,
      name,
      `${d.width}×${d.height}`,
      d.is_primary && tr("主屏", "Primary"),
      shortcutsEnabled && num <= 9 && (isMac ? `⌃⌘${num}` : `Ctrl+Alt+${num}`),
    ].filter(Boolean).join(" · ");
    return {
      id: d.id,
      textLabel: shortLabel,
      label: isPending ? (
        <span className="topbar-mon-tab-pending">
          <LoaderCircle aria-hidden size={11} />
          {shortLabel}
        </span>
      ) : shortLabel,
      title: isPending ? tr(`切换至${shortLabel}…`, `Switching to ${shortLabel}…`) : title,
      disabled: disabled || busy,
    };
  });

  const current = items[activeIndex];
  const pending = items[pendingIndex];
  const hint = pending
    ? tr(`切换至${pending.textLabel}…`, `Switching to ${pending.textLabel}…`)
    : label;
  const finishPickerInteraction = (target: HTMLSelectElement | null) => {
    if (!onPickerInteraction) return;
    onPickerInteraction(false);
    target?.blur();
  };
  return (
    <>
      <LiquidTabs
        size="xs"
        className={`topbar-mon-lg-tabs${busy ? " pending" : ""}`}
        ariaLabel={busy ? hint : label}
        activeId={activeId}
        items={items.slice(0, DIRECT_TABS)}
        onSelect={onSelect}
      />
      <label
        className={`topbar-mon-picker${items.length > DIRECT_TABS ? " overflow" : ""}${
          activeIndex >= DIRECT_TABS ? " active" : ""
        }${busy ? " pending" : ""}`}
        title={current ? `${hint} · ${current.title}` : hint}
      >
        <span aria-hidden="true">{current?.textLabel ?? "–"}/{items.length}</span>
        {busy ? <LoaderCircle aria-hidden size={12} /> : <ChevronDown aria-hidden size={12} />}
        <select
          aria-label={hint}
          aria-busy={busy}
          aria-disabled={disabled || busy}
          disabled={disabled}
          value={current?.id ?? ""}
          onFocus={() => onPickerInteraction?.(true)}
          onBlur={() => onPickerInteraction?.(false)}
          onPointerDown={(event) => {
            if (event.button === 0) onPickerInteraction?.(true);
          }}
          onClick={(event) => {
            // If clicking an option bubbles without changing the selected value,
            // release focus so fullscreen keyboard input is not trapped.
            if (event.target !== event.currentTarget) {
              finishPickerInteraction(event.currentTarget);
            }
          }}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              finishPickerInteraction(event.currentTarget);
            } else if ([" ", "ArrowUp", "ArrowDown"].includes(event.key)) {
              onPickerInteraction?.(true);
            }
          }}
          onKeyUp={(event) => {
            // A native picker may consume Escape/Enter's keydown when it closes
            // without firing onChange or onBlur (e.g. confirming the current option).
            if (event.key === "Escape" || event.key === "Enter") {
              finishPickerInteraction(event.currentTarget);
            }
          }}
          onChange={(event) => {
            const nextId = event.currentTarget.value;
            finishPickerInteraction(event.currentTarget);
            if (!busy) onSelect(nextId);
          }}
        >
          {!current && <option disabled value="">{tr("等待主机确认", "Waiting for host")}</option>}
          {items.map((item) => (
            <option key={item.id} value={item.id}>{item.title}</option>
          ))}
        </select>
      </label>
    </>
  );
}
