import { useEffect, useId, useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";

type AssistantMode = "off" | "codex" | "mcp";
type ReviewMode = "task" | "step";

interface AssistantSettings {
  available: boolean;
  codex_available: boolean;
  peer: string;
  mode: AssistantMode;
  review: ReviewMode;
}

type AssistantDraft = Pick<AssistantSettings, "peer" | "mode" | "review">;

interface UserAssistantProps {
  tr: (chinese: string, english: string) => string;
  hostEnabled: boolean;
}

export default function UserAssistant({ tr, hostEnabled }: UserAssistantProps) {
  const peerHelp = useId();
  const [saved, setSaved] = useState<AssistantSettings | null>(null);
  const [draft, setDraft] = useState<AssistantDraft>({ peer: "", mode: "off", review: "step" });
  const [saving, setSaving] = useState(false);
  const [invalidPeer, setInvalidPeer] = useState(false);
  const [error, setError] = useState("");
  const [updated, setUpdated] = useState(false);

  useEffect(() => {
    let active = true;
    void invoke<AssistantSettings>("get_user_assistant")
      .then((settings) => {
        if (active) {
          setSaved(settings);
          setDraft(settings);
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  if (!saved?.available) return null;

  const peer = draft.peer.trim().toLowerCase();
  const enabled = draft.mode !== "off";
  const changed = draft.mode !== saved.mode || (enabled && (peer !== saved.peer || draft.review !== saved.review));
  const codexUnavailable = draft.mode === "codex" && !saved.codex_available;

  function edit(fields: Partial<AssistantDraft>) {
    setDraft((current) => ({ ...current, ...fields }));
    setInvalidPeer(false);
    setError("");
    setUpdated(false);
  }

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving || !changed || codexUnavailable) return;
    if (enabled && !/^[a-f0-9]{64}$/.test(peer)) {
      setInvalidPeer(true);
      return;
    }
    setSaving(true);
    setError("");
    try {
      const settings = await invoke<AssistantSettings>("set_user_assistant", {
        peer: enabled ? peer : "",
        mode: draft.mode,
        review: draft.review,
      });
      setSaved(settings);
      setDraft(settings);
      setUpdated(true);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section className="fd-settings-group">
      <span className="fd-settings-group-title">{tr("手机 AI 助手", "Phone AI Assistant")}</span>
      <form className="fd-settings-card" onSubmit={save}>
        <label className="fd-settings-item col">
          <span className="fd-settings-copy">
            <span>{tr("助手模式", "Assistant Mode")}</span>
            <span className="fd-settings-sub">
              {tr("允许指定手机通过这台电脑的助手执行任务。", "Let one authorized phone run tasks with this computer’s assistant.")}
            </span>
          </span>
          <select className="fd-input" value={draft.mode} disabled={saving} onChange={(event) => edit({ mode: event.target.value as AssistantMode })}>
            <option value="off">{tr("关闭", "Off")}</option>
            <option value="codex" disabled={!saved.codex_available}>
              {saved.codex_available ? "Codex" : tr("Codex（未找到 CLI）", "Codex (CLI unavailable)")}
            </option>
            <option value="mcp">{tr("连接本机 MCP 助手", "Connect a local MCP assistant")}</option>
          </select>
          {draft.mode === "codex" && (
            <span className="fd-settings-sub">
              {tr(
                "Codex 会将指令和引用文字发送到该 CLI 配置的服务。",
                "Codex sends your instructions and quoted text to the service configured in its CLI.",
              )}
            </span>
          )}
          {draft.mode === "mcp" && (
            <span className="fd-settings-sub">
              {tr("在你信任的本机助手中配置 FastDesk 工具连接。", "Configure the FastDesk tool connection in a local assistant you trust.")}
            </span>
          )}
        </label>

        {enabled && (
          <>
            <label className="fd-settings-item col">
              <span>{tr("手机公开 ID", "Phone Public ID")}</span>
              <input
                className="fd-input fd-mono"
                value={draft.peer}
                disabled={saving}
                autoComplete="off"
                spellCheck={false}
                aria-invalid={invalidPeer}
                aria-describedby={peerHelp}
                onChange={(event) => edit({ peer: event.target.value })}
              />
              <span className="fd-settings-sub" id={peerHelp} role={invalidPeer ? "alert" : undefined}>
                {invalidPeer
                  ? tr("请输入 64 位十六进制公开 ID。", "Enter the 64-character hexadecimal public ID.")
                  : tr("在手机的「AI 助手授权」中复制公开 ID。", "Copy the public ID from AI Assistant Authorization on your phone.")}
              </span>
            </label>

            <label className="fd-settings-item col">
              <span>{tr("操作确认", "Action Approval")}</span>
              <select className="fd-input" value={draft.review} disabled={saving} onChange={(event) => edit({ review: event.target.value as ReviewMode })}>
                <option value="step">{tr("逐步确认", "Approve each action")}</option>
                <option value="task">{tr("按任务确认", "Approve the task")}</option>
              </select>
              <span className="fd-settings-sub">
                {draft.review === "step"
                  ? tr("每次点击、输入或运行项目检查前均需确认。", "Confirm each click, text entry, or project check before it runs.")
                  : tr("开始时一次确认任务可使用的操作范围。", "Review and approve the task’s allowed actions once before it starts.")}
              </span>
            </label>
          </>
        )}

        <div className="fd-settings-item col">
          <span className="fd-settings-sub">
            {tr(
              "启用后请在手机上重新连接。操作期间单指触碰画面可接管，保存关闭设置立即撤销助手权限。",
              "Reconnect from your phone after enabling. Touch the stream with one finger to take over. Saving the Off setting immediately revokes assistant access.",
            )}
          </span>
          {!hostEnabled && (
            <span className="fd-settings-sub">
              {tr("可先保存设置，开启「允许连入本机」后便可使用。", "You can save these settings now and use the assistant after allowing incoming connections.")}
            </span>
          )}
          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <button type="submit" className="fd-btn-sm" disabled={!changed || saving || codexUnavailable}>
              {saving ? tr("正在保存…", "Saving…") : tr("保存", "Save")}
            </button>
            {updated && <span className="fd-settings-sub" role="status">{tr("已保存", "Saved")}</span>}
          </div>
          {error && <span className="fd-settings-sub" role="alert">{error}</span>}
        </div>
      </form>
    </section>
  );
}
