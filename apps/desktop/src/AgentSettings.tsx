import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Copy } from "lucide-react";
import HelpTip from "./components/HelpTip";
import type { PeerDevice } from "./types";

const COMMAND = "/Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp";
const APPS = [
  ["Codex", `codex mcp add fastdesk -- ${COMMAND}`],
  ["Claude Code", `claude mcp add -s user fastdesk -- ${COMMAND}`],
];
const same = (a: string, b?: string | null) => a.toLowerCase() === b?.toLowerCase();

type Props = {
  tr: (zh: string, en: string) => string; devices: PeerDevice[];
  nameOf: (device: PeerDevice) => string; onToast: (text: string) => void;
};

/** Which computers AI apps on this Mac may use. Each switch is saved until it is turned off. */
export function AgentSettings({ tr, devices, nameOf, onToast }: Props) {
  const [allowed, setAllowed] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function access(change = {}) {
    setBusy(true);
    try {
      setAllowed(await invoke<string[]>("agent_access", change) ?? []);
      setError("");
    } catch { setError(tr("没有保存，请重试", "Not saved. Try again.")); }
    finally { setBusy(false); }
  }
  useEffect(() => { void access(); }, []);
  const seen = devices.filter((d, i) => !d.is_self && d.endpoint_id &&
    devices.findIndex(o => same(d.endpoint_id!, o.endpoint_id)) === i);
  // A computer that is not listed any more must still be possible to turn off.
  const rows = [
    ...seen.map(d => ({ id: d.endpoint_id!, name: nameOf(d) })),
    ...allowed.filter(id => !seen.some(d => same(id, d.endpoint_id)))
      .map(id => ({ id, name: `${tr("未显示的设备", "Unlisted device")} ${id.slice(0, 8)}` })),
  ];
  return <>
    <div className="fd-settings-group">
      <div className="fd-tip-title">
        <span className="fd-settings-group-title">{tr("允许 AI 使用的电脑", "Computers AI may use")}</span>
        <HelpTip label={tr("AI 授权说明", "AI access help")}>{tr(
          "开启一次，一直有效。这台 Mac 上的 AI 应用可以随时连接它、查看画面、操作键鼠、运行命令、传文件，这些内容可能发给 AI 服务商。你一动远端的键鼠，AI 就会让开。",
          "Stays on until you turn it off. AI apps on this Mac can connect to it, see its screen, use its mouse and keyboard, run commands and copy files at any time. What it sees may go to the AI provider. AI steps aside when you use the remote desktop."
        )}</HelpTip>
      </div>
      <div className="fd-settings-card">
        {rows.map(({ id, name }) => {
          const on = allowed.some(a => same(a, id));
          return <div key={id} className="fd-settings-item">
            <div className="fd-settings-copy"><span className="fd-agent-name" title={name}>{name}</span></div>
            <button type="button" className={`fd-switch ${on ? "on" : ""}`} role="switch" aria-checked={on}
              aria-label={name} disabled={busy} onClick={() => void access({ endpoint: id, allow: !on })} />
          </div>;
        })}
        {!rows.length && <div className="fd-settings-item">
          <span className="fd-settings-sub">{tr("还没有其他电脑", "No other computers yet")}</span></div>}
      </div>
      {error && <span className="fd-settings-sub" role="alert">{error}</span>}
    </div>
    <div className="fd-settings-group">
      <div className="fd-tip-title">
        <span className="fd-settings-group-title">{tr("添加到 AI 应用", "Add to an AI app")}</span>
        <HelpTip label={tr("添加说明", "Setup help")}>
          {tr("复制命令，在终端里运行一次。", "Copy the command and run it once in Terminal.")}
        </HelpTip>
      </div>
      <div className="fd-settings-card">
        {APPS.map(([app, command]) => <div key={app} className="fd-settings-item">
          <div className="fd-settings-copy"><span>{app}</span>
            <span className="fd-settings-sub fd-mono fd-agent-command" title={command}>{command}</span></div>
          <button type="button" className="fd-btn-sm" aria-label={tr(`复制 ${app} 命令`, `Copy ${app} command`)}
            onClick={() => void navigator.clipboard.writeText(command)
              .then(() => onToast(tr("已复制，在终端里运行一次", "Copied. Run it once in Terminal.")))
              .catch(() => onToast(tr("复制失败", "Could not copy")))}>
            <Copy size={12} />{tr("复制", "Copy")}</button>
        </div>)}
      </div>
    </div>
  </>;
}
