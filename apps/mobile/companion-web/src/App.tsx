import { useEffect, useState } from "react";
import { MonitorSmartphone, Moon, RotateCw, Smartphone, Sun } from "lucide-react";
import { INITIAL_REMOTE_FILES, SAMPLE_PEERS, deriveMasterFingerprint } from "./cryptoSim";
import { DeviceListView } from "./components/DeviceListView";
import { OnboardingView } from "./components/OnboardingView";
import { ClipboardSheet, ControlCenterSheet, FileTransferSheet } from "./components/Sheets";
import { StreamSimulatorView } from "./components/StreamSimulatorView";
import type {
  ClipboardItem,
  FrameLayout,
  PeerDevice,
  RemoteFileEntry,
  StreamOptions,
  ThemeMode,
  WorkspaceConfig,
} from "./types";

export default function App() {
  const [theme, setTheme] = useState<ThemeMode>("light");
  const [layout, setLayout] = useState<FrameLayout>(() => {
    if (typeof window === "undefined") return "portrait";
    return window.innerWidth <= 520 ||
      window.innerHeight <= 520 ||
      window.matchMedia?.("(pointer: coarse)").matches
      ? "responsive"
      : "portrait";
  });

  useEffect(() => {
    const onResize = () => {
      if (window.innerWidth <= 520 || window.innerHeight <= 520) {
        setLayout("responsive");
      }
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const [config, setConfig] = useState<WorkspaceConfig>({
    passphrase: "7K4QP-9MZ2X-H8RTV-3NW6D-B5YFC",
    rendezvousUrl: "",
    relayUrl: "",
    inviteCode: "",
  });

  const [namespaceFp, setNamespaceFp] = useState<string>("");
  const [screen, setScreen] = useState<"onboarding" | "devices" | "stream">("devices");
  const [peers, setPeers] = useState<PeerDevice[]>(SAMPLE_PEERS);
  const [activePeer, setActivePeer] = useState<PeerDevice>(SAMPLE_PEERS[0]);

  const [streamOptions, setStreamOptions] = useState<StreamOptions>({
    preset: "true_color_office",
    resolution: "2560×1600",
    fps: 120,
    chroma444: true,
    privacyScreen: true,
    localMuted: false,
    hostMuted: false,
    dpiPercent: 150,
    touchMode: "direct",
    dragLock: false,
  });

  const [sheet, setSheet] = useState<null | "control" | "files" | "clipboard">(null);
  const [remoteFiles, setRemoteFiles] = useState<RemoteFileEntry[]>(INITIAL_REMOTE_FILES);
  const [clipItems, setClipItems] = useState<ClipboardItem[]>([
    {
      id: "c1",
      direction: "桌面 → 手机",
      kind: "text",
      content: "cargo test -p fastdesk-mobile-core --all-targets",
      time: "15:40:12",
    },
  ]);

  const [taskMgrOpen, setTaskMgrOpen] = useState(false);
  const [startMenuOpen, setStartMenuOpen] = useState(false);
  const [lastEventLabel, setLastEventLabel] = useState("Ready");
  const [toast, setToast] = useState("");

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

  useEffect(() => {
    let cancelled = false;
    deriveMasterFingerprint(config.passphrase)
      .then((fp) => {
        if (!cancelled) setNamespaceFp(fp);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [config.passphrase]);

  function showToast(msg: string) {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? "" : cur)), 2000);
  }

  function handleShortcut(name: string) {
    const labelMap: Record<string, string> = {
      win: "Win",
      esc: "Esc",
      tab: "Tab",
      del: "Del",
      copy: "Ctrl+C 复制",
      paste: "Ctrl+V 粘贴",
      taskmgr: "Ctrl+Shift+Esc 任务管理器",
      ctrl_alt_del: "Ctrl+Alt+Del",
      win_l: "Win+L 锁屏",
    };
    const lbl = labelMap[name] ?? name;
    setLastEventLabel(lbl);
    showToast(`已发送 ${lbl}`);

    if (name === "taskmgr" || name === "ctrl_alt_del") {
      setTaskMgrOpen((v) => !v);
      setStartMenuOpen(false);
    } else if (name === "win") {
      setStartMenuOpen((v) => !v);
    } else if (name === "esc") {
      setTaskMgrOpen(false);
      setStartMenuOpen(false);
    } else if (name === "copy") {
      const time = new Date().toLocaleTimeString([], { hour12: false });
      setClipItems((prev) => [
        {
          id: String(Date.now()),
          direction: "桌面 → 手机",
          kind: "text",
          content: "let frame = keys.build_tunnel_auth_frame(&cli, &host, now);",
          time,
        },
        ...prev,
      ]);
    }
  }

  function handleUploadFile(dir: "::desktop" | "::downloads" | "::documents", file: File) {
    const folderPrefix =
      dir === "::desktop"
        ? "C:\\Users\\demo\\Desktop\\"
        : dir === "::downloads"
        ? "C:\\Users\\demo\\Downloads\\"
        : "C:\\Users\\demo\\Documents\\";
    setRemoteFiles((prev) => [
      {
        name: file.name,
        path: `${folderPrefix}${file.name}`,
        dir,
        is_dir: false,
        size: file.size,
        modified: "刚刚",
      },
      ...prev,
    ]);
  }

  function pushClipText(text: string) {
    const time = new Date().toLocaleTimeString([], { hour12: false });
    setClipItems((prev) => [
      {
        id: String(Date.now()),
        direction: "手机 → 桌面",
        kind: "text",
        content: text,
        time,
      },
      ...prev,
    ]);
    showToast("已同步至远端剪贴板");
  }

  function pullClipFromRemote() {
    const time = new Date().toLocaleTimeString([], { hour12: false });
    const sample = `FastDesk Host [${activePeer.hostname}] · ${time}`;
    navigator.clipboard?.writeText(sample).catch(() => {});
    setClipItems((prev) => [
      {
        id: String(Date.now()),
        direction: "桌面 → 手机",
        kind: "text",
        content: sample,
        time,
      },
      ...prev,
    ]);
    showToast("已拉取桌面剪贴板");
  }

  const screenContent = (
    <>
      {layout !== "responsive" && (
        <div className="status-bar">
          <span>9:41</span>
          <div className="dynamic-island" />
          <span style={{ fontSize: 11 }}>5G · 100%</span>
        </div>
      )}

      <div style={{ flex: 1, display: "flex", flexDirection: "column", position: "relative", overflow: "hidden" }}>
        {screen === "onboarding" && (
          <OnboardingView
            config={config}
            theme={theme}
            onToggleTheme={() => setTheme((t) => (t === "light" ? "dark" : "light"))}
            onChangeConfig={setConfig}
            onEnterWorkspace={(fp) => {
              setNamespaceFp(fp);
              setScreen("devices");
              showToast("已进入端到端加密工作区");
            }}
          />
        )}

        {screen === "devices" && (
          <DeviceListView
            config={config}
            namespaceFingerprint={namespaceFp}
            peers={peers}
            theme={theme}
            onToggleTheme={() => setTheme((t) => (t === "light" ? "dark" : "light"))}
            onEditWorkspace={() => setScreen("onboarding")}
            onRefreshPeers={() => {
              setPeers((prev) => [...prev]);
              showToast("已刷新盲化发现房间");
            }}
            onConnectPeer={(peer) => {
              setActivePeer(peer);
              setScreen("stream");
              showToast(`已通过 iroh 接入 ${peer.hostname}`);
            }}
            onOpenFiles={(peer) => {
              setActivePeer(peer);
              setSheet("files");
            }}
            onOpenClipboard={(peer) => {
              setActivePeer(peer);
              setSheet("clipboard");
            }}
            onUpdateConfig={setConfig}
          />
        )}

        {screen === "stream" && (
          <StreamSimulatorView
            peer={activePeer}
            options={streamOptions}
            onChangeOptions={setStreamOptions}
            onDisconnect={() => {
              setSheet(null);
              setTaskMgrOpen(false);
              setStartMenuOpen(false);
              setLastEventLabel("Ready");
              setScreen("devices");
              showToast("已断开远端桌面");
            }}
            onOpenControlCenter={() => setSheet("control")}
            onOpenFiles={() => setSheet("files")}
            onOpenClipboard={() => setSheet("clipboard")}
            onShortcutAction={handleShortcut}
            taskMgrOpen={taskMgrOpen}
            startMenuOpen={startMenuOpen}
            lastEventLabel={lastEventLabel}
          />
        )}

        {sheet === "control" && (
          <ControlCenterSheet
            peer={activePeer}
            options={streamOptions}
            onChangeOptions={setStreamOptions}
            onShortcut={handleShortcut}
            onDisconnect={() => {
              setSheet(null);
              setTaskMgrOpen(false);
              setStartMenuOpen(false);
              setLastEventLabel("Ready");
              setScreen("devices");
            }}
            onClose={() => setSheet(null)}
            onNotice={showToast}
          />
        )}

        {sheet === "files" && (
          <FileTransferSheet
            peer={activePeer}
            files={remoteFiles}
            onUploadFile={handleUploadFile}
            onClose={() => setSheet(null)}
            onNotice={showToast}
          />
        )}

        {sheet === "clipboard" && (
          <ClipboardSheet
            peer={activePeer}
            items={clipItems}
            onPushText={pushClipText}
            onPullRemote={pullClipFromRemote}
            onClose={() => setSheet(null)}
          />
        )}

        {toast && <div className="toast-pill">{toast}</div>}
      </div>

      {layout !== "responsive" && (
        <div className="home-indicator-wrap">
          <div className="home-indicator" />
        </div>
      )}
    </>
  );

  return (
    <div className={`stage-shell ${layout === "responsive" ? "responsive-mode" : ""}`}>
      {layout !== "responsive" && (
        <div className="stage-toolbar">
          <div className="stage-brand">
            <span>FastDesk Mobile Companion</span>
          </div>
          <div className="stage-pill-group">
            <button
              className={`stage-pill-btn ${layout === "portrait" ? "active" : ""}`}
              onClick={() => setLayout("portrait")}
            >
              <Smartphone size={13} />
              <span>竖屏</span>
            </button>
            <button
              className={`stage-pill-btn ${layout === "landscape" ? "active" : ""}`}
              onClick={() => setLayout("landscape")}
            >
              <RotateCw size={13} />
              <span>横屏串流</span>
            </button>
            <button
              className="stage-pill-btn"
              onClick={() => setLayout("responsive")}
            >
              <MonitorSmartphone size={13} />
              <span>铺满</span>
            </button>
          </div>
          <div className="stage-pill-group">
            <button
              className={`stage-pill-btn ${theme === "light" ? "active" : ""}`}
              onClick={() => setTheme("light")}
            >
              <Sun size={13} />
              <span>浅色</span>
            </button>
            <button
              className={`stage-pill-btn ${theme === "dark" ? "active" : ""}`}
              onClick={() => setTheme("dark")}
            >
              <Moon size={13} />
              <span>深色</span>
            </button>
          </div>
        </div>
      )}

      {layout === "responsive" ? (
        <div className="responsive-screen">
          <div
            style={{
              display: "flex",
              justifyContent: "flex-end",
              padding: "6px 12px 0",
              gap: 6,
            }}
          >
            <button
              className="secondary-btn"
              style={{ padding: "4px 10px", fontSize: 11 }}
              onClick={() => setLayout("portrait")}
            >
              返回 iPhone 模拟器框
            </button>
          </div>
          {screenContent}
        </div>
      ) : (
        <div className={`iphone-bezel ${layout === "landscape" ? "landscape" : ""}`}>
          <div className="iphone-screen">{screenContent}</div>
        </div>
      )}
    </div>
  );
}
