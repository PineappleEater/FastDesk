import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Group, Member } from "./DeviceGroupPanel";

const PLATFORM: Record<string, string> = {
  windows: "Windows", macos: "macOS", linux: "Linux", ios: "iPhone / iPad", android: "Android",
};
type Props = {
  tr: (zh: string, en: string) => string; data?: Group; onUpdated: (group: Group) => void;
};

/** Asks about a device waiting to join, over whatever page is open. */
export function JoinRequestDialog({ tr, data, onUpdated }: Props) {
  const [current, setCurrent] = useState<Member | null>(null);
  const [later, setLater] = useState<string[]>([]);
  const [state, setState] = useState<"ask" | "busy" | "done" | "failed">("ask");
  const [settled, setSettled] = useState("");
  const answering = useRef(false);
  const pending = data?.offline ? undefined : data?.requests;

  // Keep the request on screen in place. A newer one must not slide in under a click.
  useEffect(() => {
    if (!pending || state !== "ask") return;
    const waiting = pending.filter(r => !later.includes(r.request_id));
    setCurrent(shown => waiting.find(r => r.request_id === shown?.request_id) ?? waiting[0] ?? null);
  }, [pending, later, state]);
  // Ignore a click or key press that was already on its way when the request appeared.
  const id = current?.request_id ?? "";
  useEffect(() => {
    if (!id) return;
    (document.activeElement as HTMLElement | null)?.blur();
    const timer = window.setTimeout(() => setSettled(id), 600);
    return () => window.clearTimeout(timer);
  }, [id]);
  useEffect(() => {
    if (state !== "done" && state !== "failed") return;
    const timer = window.setTimeout(() => {
      if (state === "failed") {
        void invoke<Group>("device_group_status", { refresh: true }).then(onUpdated).catch(() => {});
      }
      setState("ask");
    }, state === "done" ? 1400 : 4000);
    return () => window.clearTimeout(timer);
  }, [state]);

  if (!current) return null;
  const blocked = state !== "ask" || settled !== id;
  const { profile, identity } = current;
  async function answer(action: "approve" | "reject") {
    if (blocked || answering.current) return;
    answering.current = true;
    setState("busy");
    try {
      onUpdated(await invoke<Group>("device_group_action", { action, edit: { target: identity, request_id: id } }));
      setState(action === "approve" ? "done" : "ask");
    } catch { setState("failed"); }
    finally { answering.current = false; }
  }
  const count = pending?.length ?? 0;
  return <div className="fd-modal-mask fd-join-mask">
    <div className="fd-modal fd-join" role="alertdialog" aria-modal="true" aria-labelledby="fd-join-title">
      <strong id="fd-join-title">{state === "done" ? tr("已允许加入", "Device added") :
        tr("新设备想加入“我的设备”", "A new device wants to join My devices")}</strong>
      <div className="fd-join-device">
        <span>{[profile.name, PLATFORM[profile.platform]].filter(Boolean).join(" · ")}</span>
        <code className="fd-mono">{id.slice(0, 8)}</code>
      </div>
      {state === "failed" ? <p className="fd-join-error" role="alert">{tr("没有成功。申请可能已过期，或已在其他设备上处理。", "That didn't work. The request may have expired or been answered on another device.")}</p> :
        <p>{tr("请核对新设备上的代码是否相同。加入后，它可以控制你的电脑。如果不是你在添加，请拒绝。", "Check that the new device shows the same code. Once added, it can control your computers. Decline if you did not start this.")}</p>}
      <div className="fd-join-actions">
        <button className="fd-btn-sm" disabled={state === "busy" || state === "done"} onClick={() => {
          setLater(ids => [...ids, id]);
          setState("ask");
        }}>{count > 1 ? tr(`稍后（共 ${count} 台）`, `Later (${count} waiting)`) : tr("稍后", "Later")}</button>
        <span />
        <button className="fd-btn-sm" disabled={blocked} onClick={() => void answer("reject")}>{tr("拒绝", "Decline")}</button>
        <button className="fd-btn-primary" disabled={blocked} onClick={() => void answer("approve")}>{tr("允许", "Allow")}</button>
      </div>
    </div>
  </div>;
}
