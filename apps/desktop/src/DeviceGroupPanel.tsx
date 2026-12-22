import { useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import HelpTip from "./components/HelpTip";
import { Check, Laptop, Monitor, RefreshCw, Smartphone, Star, Trash2 } from "lucide-react";

export type Member = {
  identity: string; endpoint: string; request_id: string; is_self: boolean;
  profile: { name: string; platform: string; note: string; group: string; favorite: boolean };
};
export type Group = {
  enabled: boolean; group_id: string; offline: boolean; admitted: boolean;
  members: Member[]; requests: Member[];
};
type Props = {
  tr: (zh: string, en: string) => string; data?: Group;
  /** All devices already shows the computers, so there this adds the phones and the recovery key. */
  page?: boolean; onManage?: () => void;
  onUpdated: (group: Group) => void; onLegacy?: () => void;
};
export const PLATFORM: Record<string, string> = {
  windows: "Windows", macos: "macOS", linux: "Linux", ios: "iPhone / iPad", android: "Android",
};
const isPhone = (platform: string) => platform === "ios" || platform === "android";
const icon = (platform: string) => isPhone(platform) ? <Smartphone size={14} />
  : platform === "macos" ? <Laptop size={14} /> : <Monitor size={14} />;

export function DeviceGroupPanel({ tr, data, page, onManage, onUpdated, onLegacy }: Props) {
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState("");
  const [editing, setEditing] = useState("");
  const [backup, setBackup] = useState("");
  async function run(command: string, params = {}) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      if (command === "device_group_recovery") setBackup(await invoke<string>(command));
      else onUpdated(await invoke<Group>(command, params));
      setConfirm("");
      setEditing("");
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }
  function change(action: string, member: Member, info = {}) {
    void run("device_group_action", { action, edit: {
      target: member.identity, request_id: member.request_id, ...info,
    } });
  }
  const cancel = <button className="fd-btn-sm" onClick={() => setConfirm("")}>{tr("取消", "Cancel")}</button>;
  const disabled = busy || data?.offline;
  const members = data?.members.filter(m => !page || isPhone(m.profile.platform)) ?? [];
  const requests = page ? [] : data?.requests ?? [];
  return <div className={page ? "fd-group-panel page" : `fd-host-card fd-group-panel ${data?.admitted && !requests.length ? "fit" : ""}`}
    style={{ "--rows": members.length } as CSSProperties}>
    {(!page || !!members.length) && <div className="fd-group-title">
      <strong className={page ? "fd-section-title" : ""}>{page ? tr("手机与平板", "Phones and tablets") : tr("我的设备", "My devices")}
        {data?.enabled && <span>{members.length}</span>}</strong>
      {!page && <div className="fd-group-actions">
        <button className="fd-btn-sm" disabled={busy} aria-label={tr("刷新", "Refresh")} title={tr("刷新", "Refresh")}
          onClick={() => void run("device_group_status", { refresh: true })}><RefreshCw size={12} /></button>
        {data?.enabled && <button className="fd-btn-sm" onClick={onManage}>{tr("管理", "Manage")}</button>}
      </div>}
    </div>}
    {!data?.enabled && <>
      <p>{tr("启用后需重新扫码配对。旧设备记录和自动解锁密码将清除。所有设备都能添加和移除其他设备。", "Pair again after enabling sync. Old device records and saved unlock passwords will be cleared. Every device can add and remove others.")}</p>
      <div className="fd-group-actions">
        <button className="fd-btn-primary" disabled={busy} onClick={() => void run("create_device_group")}>{tr("启用同步", "Enable sync")}</button>
        <button className="fd-btn-sm" onClick={onLegacy}>{tr("使用旧版配对", "Legacy pairing")}</button>
      </div>
    </>}
    {data?.offline && <p role="status">{tr("离线，显示上次同步的设备", "Offline · showing saved devices")}</p>}
    {data?.enabled && !data.admitted && <p>{tr("此设备已移除，请重新扫码。", "Device removed. Scan a new invitation.")}</p>}
    {requests.map(m => <div key={m.request_id} className="fd-group-member">
      <div className="fd-group-name"><strong>{m.profile.name}</strong>
        <span>{tr("核对后允许加入", "Verify before joining")} · {m.request_id.slice(0, 8)}</span></div>
      <button className="fd-btn-sm" disabled={disabled} onClick={() => change("reject", m)}>{tr("拒绝", "Decline")}</button>
      <button className="fd-btn-primary" disabled={disabled} onClick={() => change("approve", m)}><Check size={13} />{tr("允许", "Allow")}</button>
    </div>)}
    {!!members.length && <div className="fd-group-list">{members.map(m => <div key={m.identity} className="fd-group-member-block">
      <div className="fd-group-member">
        <span className="fd-os-badge">{icon(m.profile.platform)}</span>
        <button className="fd-group-name" disabled={disabled}
          title={tr("修改名称和分组", "Edit name and group")} onClick={() => setEditing(editing === m.identity ? "" : m.identity)}>
          <strong>{m.profile.note || m.profile.name}</strong>
          <span>{[PLATFORM[m.profile.platform] ?? m.profile.platform, m.is_self && tr("本机", "This device"), m.profile.group].filter(Boolean).join(" · ")}</span>
        </button>
        <button className="fd-btn-sm" disabled={disabled} aria-label={tr("收藏", "Favorite")} aria-pressed={m.profile.favorite}
          onClick={() => change("profile", m, { favorite: !m.profile.favorite })}>
          <Star size={13} fill={m.profile.favorite ? "currentColor" : "none"} />
        </button>
        {/* This device cannot be removed. The hidden button keeps its star in line with the others. */}
        <button className="fd-btn-sm fd-group-remove" disabled={disabled || m.is_self} style={m.is_self ? { visibility: "hidden" } : undefined}
          aria-label={tr("移除设备", "Remove device")} onClick={() => setConfirm(m.identity)}><Trash2 size={13} /></button>
      </div>
      {editing === m.identity && <form className="fd-group-fields" onSubmit={e => {
        e.preventDefault();
        const form = new FormData(e.currentTarget);
        change("profile", m, { note: form.get("note"), group: form.get("group") });
      }}>
        <input className="fd-input" name="note" placeholder={tr("备注名", "Display name")} defaultValue={m.profile.note} maxLength={48} />
        <input className="fd-input" name="group" placeholder={tr("分组", "Group")} defaultValue={m.profile.group} maxLength={64} />
        <button className="fd-btn-sm" disabled={disabled}>{tr("保存", "Save")}</button>
      </form>}
      {confirm === m.identity && <div className="fd-group-confirm" role="alert">
        <p>{tr("从所有设备移除？原恢复密钥将失效。", "Remove everywhere? The recovery key will expire.")}</p>
        <div className="fd-group-actions"><button className="fd-btn-danger" disabled={disabled}
          onClick={() => change("remove", m)}>{tr("移除", "Remove")}</button>{cancel}</div>
      </div>}
    </div>)}</div>}
    {page && data?.admitted && <details className="fd-group-recovery" onToggle={e => { if (!e.currentTarget.open) setBackup(""); }}>
      <summary>{tr("恢复密钥", "Recovery key")}</summary>
      {backup ? <textarea className="fd-input" readOnly value={backup} onFocus={e => e.target.select()} /> :
        <span className="fd-tip-title"><button className="fd-btn-sm" disabled={disabled} onClick={() => void run("device_group_recovery")}>{tr("生成新密钥", "Generate new key")}</button>
          <HelpTip label={tr("恢复密钥说明", "Recovery key help")}>
            {tr("新密钥会替换旧密钥。请离线保管，恢复时其他设备将全部移除。", "Replaces your old key. Store offline. Restoring removes all other devices.")}
          </HelpTip></span>}
    </details>}
    {error && <p className="fd-group-error" role="alert">{error}</p>}
  </div>;
}
