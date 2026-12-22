import { useEffect, useState } from "react";
import type { FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Copy, ExternalLink, Pencil, Plus, Search, Settings2, Trash2 } from "lucide-react";
import HelpTip from "./components/HelpTip";
import { useI18n } from "./i18n";
import type { PeerDevice } from "./types";

export type ForwardRule = {
  id: string; name: string; remote_host: string; remote_port: number; local_port: number;
  scheme: "" | "http" | "https"; auto_start: boolean;
};
type Problem = { code: string; detail: string };
type Access = { host: string; user: string; port: number };
export type ForwardView = {
  device: string; access: Access;
  rules: (ForwardRule & { state: "off" | "connecting" | "on" | "retrying"; problem: Problem | null })[];
};
type Tr = (zh: string, en: string) => string;
type Service = { zh: string; en: string; port: number; scheme: ForwardRule["scheme"]; os?: PeerDevice["os"] };

// Shown as starting points, and used to name the ports a scan finds.
const SERVICES: Service[] = [
  { zh: "远程桌面 (RDP)", en: "Remote Desktop (RDP)", port: 3389, scheme: "", os: "windows" },
  { zh: "屏幕共享 (VNC)", en: "Screen Sharing (VNC)", port: 5900, scheme: "", os: "macos" },
  { zh: "Jupyter", en: "Jupyter", port: 8888, scheme: "http" },
  { zh: "TensorBoard", en: "TensorBoard", port: 6006, scheme: "http" },
  { zh: "网页开发 (Vite)", en: "Web dev (Vite)", port: 5173, scheme: "http" },
  { zh: "网页开发 (Node)", en: "Web dev (Node)", port: 3000, scheme: "http" },
  { zh: "Ollama", en: "Ollama", port: 11434, scheme: "http" },
  { zh: "PostgreSQL", en: "PostgreSQL", port: 5432, scheme: "" },
  { zh: "MySQL", en: "MySQL", port: 3306, scheme: "" },
  { zh: "Redis", en: "Redis", port: 6379, scheme: "" },
];
const KNOWN: Service[] = [
  ...SERVICES,
  { zh: "SSH", en: "SSH", port: 22, scheme: "" },
  { zh: "网页 (HTTP)", en: "Web (HTTP)", port: 80, scheme: "http" },
  { zh: "网页 (HTTPS)", en: "Web (HTTPS)", port: 443, scheme: "https" },
  { zh: "网页服务", en: "Web service", port: 8080, scheme: "http" },
  { zh: "网页服务", en: "Web service", port: 8000, scheme: "http" },
  { zh: "Gradio", en: "Gradio", port: 7860, scheme: "http" },
  { zh: "MongoDB", en: "MongoDB", port: 27017, scheme: "" },
];

/** Must match `device_key` in port_forward.rs. */
export const deviceKey = (d: PeerDevice) => (d.endpoint_id || d.name).toLowerCase();
export const activeCount = (views: ForwardView[], device?: PeerDevice | null) => views
  .filter(v => !device || v.device === deviceKey(device))
  .reduce((n, v) => n + v.rules.filter(r => r.state === "on").length, 0);

function explain(p: Problem, tr: Tr, own: boolean) {
  switch (p.code) {
    case "auth": return tr("SSH 拒绝登录。请检查用户名，并把本机公钥加入远端的 authorized_keys。", "SSH refused the login. Check the user name and add this computer's public key to authorized_keys there.");
    case "refused": return tr("远端没有开启 SSH 服务，或端口不对。", "SSH is not running there, or the port is wrong.");
    case "unreachable": return tr("连不上远端的 SSH。请确认两台设备在同一局域网或 Tailscale 内。", "SSH on that device can't be reached. Both devices need the same LAN or Tailscale network.");
    case "no_address": return tr("没有找到这台设备的局域网或 Tailscale 地址。可以在 SSH 设置里填写地址。", "No LAN or Tailscale address was found for this device. Enter one under SSH settings.");
    case "offline": return tr("设备不在线。", "The device is offline.");
    case "host_key": return tr("远端的 SSH 指纹变了。确认是同一台设备后，从 known_hosts 删除旧记录。", "The SSH fingerprint changed. If this is the same device, remove its old entry from known_hosts.");
    case "port_busy": return tr("本机端口已被其他程序或规则占用。", "Another program or rule is using the local port.");
    case "port_denied": return tr("系统不允许使用这个本机端口。请换成 1024 以上的端口。", "The system does not allow this local port. Use one above 1024.");
    case "no_ssh": return tr("本机没有 ssh 命令。", "The ssh command is missing on this computer.");
    default: return own && p.detail ? p.detail.split("\n").at(-1)! : tr("连接中断。", "The connection dropped.");
  }
}

type Props = {
  tr: Tr; devices: PeerDevice[]; selected: PeerDevice; views: ForwardView[];
  nameOf: (d: PeerDevice) => string; onSelect: (d: PeerDevice) => void;
  onViews: (views: ForwardView[]) => void; toast: (text: string) => void;
};

export function PortForwardPanel({ tr, devices, selected, views, nameOf, onSelect, onViews, toast }: Props) {
  const key = deviceKey(selected);
  const view = views.find(v => v.device === key);
  const rules = view?.rules ?? [];
  const [form, setForm] = useState<ForwardRule | null>(null);
  const [access, setAccess] = useState<Access | null>(null);
  const [error, setError] = useState("");
  const [failed, setFailed] = useState<Record<string, Problem>>({});
  const [scan, setScan] = useState<{ busy: boolean; ports?: number[]; problem?: Problem }>({ busy: false });
  useEffect(() => {
    setForm(null); setAccess(null); setError(""); setScan({ busy: false });
  }, [key]);

  const { loc } = useI18n();
  const report = (e: unknown) => setError(loc(String(e)));
  async function draft(service?: Service) {
    const port = service?.port ?? 0;
    let local = port;
    if (port) local = await invoke<number>("suggest_local_port", { remotePort: port }).catch(() => port);
    setError(""); setAccess(null);
    setForm({ id: "", name: service ? tr(service.zh, service.en) : "", remote_host: "127.0.0.1",
      remote_port: port, local_port: local, scheme: service?.scheme ?? "http", auto_start: false });
  }
  async function toggle(rule: ForwardView["rules"][number]) {
    setFailed(({ [rule.id]: _, ...rest }) => rest);
    try {
      if (rule.state !== "off") onViews(await invoke<ForwardView[]>("stop_port_forward", { device: key, id: rule.id }));
      else {
        const problem = await invoke<Problem | null>("start_port_forward", { device: key, id: rule.id });
        if (problem) setFailed(all => ({ ...all, [rule.id]: problem }));
      }
    } catch (e) { toast(loc(String(e))); }
  }
  async function save(e: FormEvent) {
    e.preventDefault();
    if (!form) return;
    const name = form.name.trim() || tr(`端口 ${form.remote_port}`, `Port ${form.remote_port}`);
    try {
      const known = new Set(rules.map(r => r.id));
      const next = await invoke<ForwardView[]>("save_port_forward", { device: key, rule: { ...form, name } });
      onViews(next);
      setForm(null); setError("");
      setFailed(({ [form.id]: _, ...rest }) => rest);
      // A new rule is meant to be used now.
      const added = next.find(v => v.device === key)?.rules.find(r => !known.has(r.id));
      if (added) await toggle(added);
    } catch (e) { report(e); }
  }
  async function saveAccess(e: FormEvent) {
    e.preventDefault();
    try {
      onViews(await invoke<ForwardView[]>("save_forward_access", { device: key, access }));
      setAccess(null); setError(""); setFailed({});
    } catch (e) { report(e); }
  }
  async function look() {
    setScan({ busy: true });
    try { setScan({ busy: false, ports: await invoke<number[]>("scan_remote_ports", { device: key }) }); }
    catch (e) { setScan({ busy: false, problem: typeof e === "object" && e ? e as Problem : { code: "other", detail: String(e) } }); }
  }
  const port = (text: string) => Math.min(65535, Number(text.replace(/\D/g, "")) || 0);
  const templates = SERVICES.filter(s => !s.os || s.os === selected.os);
  const offered = scan.ports?.filter(p => !rules.some(r => r.remote_port === p && r.remote_host === "127.0.0.1"));

  return <div className="fd-pf">
    <nav className="fd-pf-devices" aria-label={tr("设备", "Devices")}>
      {devices.map(d => {
        const v = views.find(x => x.device === deviceKey(d));
        const on = activeCount(views, d);
        return <button key={d.id} type="button" className={`fd-pf-device ${d.id === selected.id ? "active" : ""}`}
          aria-current={d.id === selected.id} title={nameOf(d)} onClick={() => onSelect(d)}>
          <span className={`fd-status-dot ${d.online ? "online" : "offline"}`} />
          <span className="fd-pf-name">{nameOf(d)}</span>
          {!!v?.rules.length && <span className="fd-num">{on}/{v.rules.length}</span>}
        </button>;
      })}
    </nav>
    <section className="fd-pf-main">
      <div className="fd-pf-bar">
        <button className="fd-btn-primary" onClick={() => void draft()}><Plus size={13} />{tr("添加规则", "Add rule")}</button>
        <button className="fd-btn-sm" disabled={scan.busy} onClick={() => void look()}>
          <Search size={12} />{scan.busy ? tr("检测中", "Checking") : tr("检测远端服务", "Find services")}
        </button>
        <span />
        <button className="fd-btn-sm" onClick={() => { setForm(null); setError(""); setAccess(access ? null : view?.access ?? { host: "", user: "", port: 0 }); }}>
          <Settings2 size={12} />{tr("SSH 设置", "SSH settings")}
        </button>
        <HelpTip label={tr("端口转发说明", "Port forwarding help")}>
          {tr("把远端的服务映射到本机端口，在本机打开就能用。需要远端开启 SSH，并允许本机用密钥登录。每台设备的规则和 SSH 设置分开保存。", "Makes a service on the other device available on a port of this computer. The other device needs SSH and must accept this computer's key. Rules and SSH settings are saved per device.")}
        </HelpTip>
      </div>

      {access && <form className="fd-pf-form" onSubmit={saveAccess}>
        <div className="fd-pf-field wide"><span className="fd-pf-label"><label htmlFor="pf-ssh-host">{tr("地址", "Address")}</label>
          <HelpTip label={tr("地址说明", "Address help")}>
            {tr("地址可以填 IP、主机名，或 ~/.ssh/config 里的名称。", "The address can be an IP, a host name or a name from ~/.ssh/config.")}
          </HelpTip></span>
          <input id="pf-ssh-host" className="fd-input" value={access.host} placeholder={tr("自动", "Automatic")} spellCheck={false}
            onChange={e => setAccess({ ...access, host: e.target.value })} /></div>
        <label>{tr("用户名", "User")}
          <input className="fd-input" value={access.user} placeholder={tr("自动", "Automatic")} spellCheck={false}
            onChange={e => setAccess({ ...access, user: e.target.value })} /></label>
        <label>{tr("SSH 端口", "SSH port")}
          <input className="fd-input fd-mono" inputMode="numeric" value={access.port || ""} placeholder="22"
            onChange={e => setAccess({ ...access, port: port(e.target.value) })} /></label>
        {error && <p className="fd-pf-error" role="alert">{error}</p>}
        <div className="fd-pf-submit">
          <button type="button" className="fd-btn-sm" onClick={() => setAccess(null)}>{tr("取消", "Cancel")}</button>
          <button className="fd-btn-primary">{tr("保存", "Save")}</button>
        </div>
      </form>}

      {form && <form className="fd-pf-form" onSubmit={save}>
        <label className="wide">{tr("名称", "Name")}
          <input className="fd-input" value={form.name} maxLength={48} autoFocus
            onChange={e => setForm({ ...form, name: e.target.value })} /></label>
        <label>{tr("远端端口", "Remote port")}
          <input className="fd-input fd-mono" inputMode="numeric" required value={form.remote_port || ""}
            onChange={e => setForm({ ...form, remote_port: port(e.target.value) })}
            onBlur={() => {
              if (form.remote_port && !form.local_port) {
                void invoke<number>("suggest_local_port", { remotePort: form.remote_port })
                  .then(p => setForm(f => f && !f.local_port ? { ...f, local_port: p } : f)).catch(() => {});
              }
            }} /></label>
        <label>{tr("本机端口", "Local port")}
          <input className="fd-input fd-mono" inputMode="numeric" required value={form.local_port || ""}
            onChange={e => setForm({ ...form, local_port: port(e.target.value) })} /></label>
        <div className="fd-pf-field"><span className="fd-pf-label"><label htmlFor="pf-remote-host">{tr("远端地址", "Remote address")}</label>
          <HelpTip label={tr("远端地址说明", "Remote address help")}>
            {tr("127.0.0.1 指远端设备自己。也可以填它所在局域网里的其他设备，例如 NAS。", "127.0.0.1 is the remote device itself. You can also enter another machine on its network, such as a NAS.")}
          </HelpTip></span>
          <input id="pf-remote-host" className="fd-input fd-mono" value={form.remote_host} spellCheck={false}
            onChange={e => setForm({ ...form, remote_host: e.target.value })} /></div>
        <label>{tr("类型", "Type")}
          <select className="fd-select" value={form.scheme}
            onChange={e => setForm({ ...form, scheme: e.target.value as ForwardRule["scheme"] })}>
            <option value="http">{tr("网页 (http)", "Web (http)")}</option>
            <option value="https">{tr("网页 (https)", "Web (https)")}</option>
            <option value="">{tr("其他", "Other")}</option>
          </select></label>
        <label className="wide fd-pf-check">
          <input type="checkbox" checked={form.auto_start} onChange={e => setForm({ ...form, auto_start: e.target.checked })} />
          {tr("启动 FastDesk 时自动开启", "Turn on when FastDesk starts")}</label>
        {error && <p className="fd-pf-error" role="alert">{error}</p>}
        <div className="fd-pf-submit">
          <button type="button" className="fd-btn-sm" onClick={() => setForm(null)}>{tr("取消", "Cancel")}</button>
          <button className="fd-btn-primary" disabled={!form.remote_port || !form.local_port}>
            {form.id ? tr("保存", "Save") : tr("保存并开启", "Save and turn on")}</button>
        </div>
      </form>}

      {scan.problem && <p className="fd-pf-error" role="alert" title={scan.problem.detail}>{explain(scan.problem, tr, true)}</p>}
      {offered && <div className="fd-pf-group">
        <h4>{tr("远端正在运行", "Running there")}</h4>
        {offered.length ? <div className="fd-pf-chips">{offered.slice(0, 40).map(p => {
          const s = KNOWN.find(x => x.port === p) ?? { zh: "", en: "", port: p, scheme: "http" as const };
          return <button key={p} className="fd-btn-sm" onClick={() => void draft(s)}>
            {s.zh && <span>{tr(s.zh, s.en)}</span>}<span className="fd-mono">{p}</span></button>;
        })}</div> : <p>{tr("没有发现新的服务。", "No new services found.")}</p>}
      </div>}

      <ul className="fd-pf-rules">{rules.map(r => {
        const problem = r.state === "off" ? failed[r.id] : r.problem;
        const address = `${r.scheme ? r.scheme + "://" : ""}127.0.0.1:${r.local_port}`;
        const status = { off: tr("未开启", "Off"), connecting: tr("连接中", "Connecting"), on: tr("已开启", "On"), retrying: tr("重试中", "Retrying") }[r.state];
        return <li key={r.id}>
          <button type="button" role="switch" aria-checked={r.state !== "off"} aria-label={r.name}
            className={`fd-switch ${r.state !== "off" ? "on" : ""}`} onClick={() => void toggle(r)} />
          <div className="fd-pf-rule">
            <div><strong title={r.name}>{r.name}</strong>
              <span className={`fd-pf-state ${r.state}`}>{status}</span>
              {r.auto_start && <span className="fd-pf-state">{tr("自动开启", "Automatic")}</span>}</div>
            <div className="fd-pf-route" title={`127.0.0.1:${r.local_port} → ${r.remote_host}:${r.remote_port}`}>
              {tr("本机", "Local")} <span className="fd-mono">{r.local_port}</span> → {tr("远端", "Remote")} <span className="fd-mono">
                {r.remote_host === "127.0.0.1" ? "" : r.remote_host + ":"}{r.remote_port}</span></div>
          </div>
          <div className="fd-pf-actions">
            {r.scheme && <button className="fd-btn-sm" disabled={r.state !== "on"}
              onClick={() => void invoke("open_external_url", { url: address }).catch(e => toast(loc(String(e))))}>
              <ExternalLink size={12} />{tr("打开", "Open")}</button>}
            <button className="fd-btn-sm" aria-label={tr("复制地址", "Copy address")} title={tr("复制地址", "Copy address")}
              onClick={() => void navigator.clipboard.writeText(address).then(() => toast(tr(`已复制 ${address}`, `Copied ${address}`)))}><Copy size={12} /></button>
            <button className="fd-btn-sm" aria-label={tr("编辑", "Edit")} title={tr("编辑", "Edit")}
              onClick={() => { const { state: _s, problem: _p, ...rule } = r; setError(""); setAccess(null); setForm(rule); }}><Pencil size={12} /></button>
            <button className="fd-btn-sm" aria-label={tr("删除", "Delete")} title={tr("删除", "Delete")}
              onClick={() => void invoke<ForwardView[]>("delete_port_forward", { device: key, id: r.id }).then(onViews).catch(e => toast(loc(String(e))))}><Trash2 size={12} /></button>
          </div>
          {problem && <p className="fd-pf-error" title={problem.detail}>{explain(problem, tr, r.state === "off")}</p>}
        </li>;
      })}</ul>
      {!rules.length && !form && !access && <p>{tr("这台设备还没有规则。", "No rules for this device yet.")}</p>}
      {!form && !access && <div className="fd-pf-group">
        <h4>{tr("常用服务", "Common services")}</h4>
        <div className="fd-pf-chips">{templates.map(s => <button key={s.port} className="fd-btn-sm" onClick={() => void draft(s)}>
          <span>{tr(s.zh, s.en)}</span><span className="fd-mono">{s.port}</span></button>)}</div>
      </div>}
    </section>
  </div>;
}
