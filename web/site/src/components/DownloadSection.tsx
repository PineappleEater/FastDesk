import { Download, ExternalLink, Laptop, Monitor, Smartphone } from "lucide-react";
import type { PlatformKind } from "./Navbar";

const RELEASES_BASE = "https://github.com/PineappleEater/FastDesk/releases/latest/download";

export interface DownloadItem {
  id: PlatformKind;
  name: string;
  role: string;
  spec: string;
  fileName: string;
  url: string;
  note: string;
}

export const DOWNLOAD_ITEMS: DownloadItem[] = [
  {
    id: "mac",
    name: "macOS (Apple Silicon)",
    role: "控制端 + 被控端一体",
    spec: "macOS 13+ · 零外部依赖 .dmg",
    fileName: "FastDesk_0.1.0_arm64.dmg",
    url: `${RELEASES_BASE}/FastDesk_0.1.0_arm64.dmg`,
    note: "内置 VideoToolbox + Metal 120Hz 渲染器与 Sidecar；首次运行若提示未公证，在系统设置「隐私与安全性」点一次「仍要打开」。",
  },
  {
    id: "windows",
    name: "Windows (x64)",
    role: "控制端 + 被控端一体",
    spec: "Windows 10 / 11 · .exe 整合版",
    fileName: "FastDesk-Setup-0.1.0-x64.exe",
    url: `${RELEASES_BASE}/FastDesk-Setup-0.1.0-x64.exe`,
    note: "包含 MediaFoundation D3D11 客户端、Sidecar 后台服务与 Apollo 虚拟屏引导，安装即支持互控与防窥黑屏。",
  },
  {
    id: "android",
    name: "Android",
    role: "移动控制端",
    spec: "Android 9+ · 通用 .apk",
    fileName: "FastDesk-Android-universal.apk",
    url: `${RELEASES_BASE}/FastDesk-Android-universal.apk`,
    note: "内置 Rust 零知识 P2P 内核、MediaCodec 低延迟解码、扫码加入与手机触控板。",
  },
  {
    id: "ios",
    name: "iOS / iPadOS",
    role: "移动控制端",
    spec: "iOS 16+ · .ipa 安装包",
    fileName: "FastDesk-iOS.ipa",
    url: `${RELEASES_BASE}/FastDesk-iOS.ipa`,
    note: "SwiftUI + AVSampleBufferDisplayLayer 硬件解码，可通过 AltStore / Sideloadly 或自签安装。",
  },
];

function iconFor(id: PlatformKind) {
  if (id === "mac") return <Laptop size={16} color="var(--text-2)" />;
  if (id === "windows") return <Monitor size={16} color="var(--text-2)" />;
  return <Smartphone size={16} color="var(--text-2)" />;
}

export function DownloadSection({ detectedOs }: { detectedOs: PlatformKind }) {
  return (
    <section id="downloads" className="section-block">
      <div className="site-container">
        <div className="section-head">
          <h2 className="section-title">全平台安装即连</h2>
          <p className="section-desc">
            安装桌面端无需单独下载“被控版”；两台设备安装后互扫二维码或粘贴配对链接，即可默认 P2P 点对点直连。
          </p>
        </div>

        <div className="dl-grid">
          {DOWNLOAD_ITEMS.map((item) => {
            const isRec = item.id === detectedOs;
            return (
              <div key={item.id} className={`dl-card ${isRec ? "recommended" : ""}`}>
                <div style={{ display: "flex", flexDirection: "column", gap: 9 }}>
                  <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                    {iconFor(item.id)}
                    <span className="dl-badge">
                      {isRec ? "当前设备推荐" : item.role}
                    </span>
                  </div>
                  <div>
                    <h3 style={{ fontSize: 15, fontWeight: 600 }}>{item.name}</h3>
                    <div className="mono" style={{ fontSize: 11, color: "var(--text-3)", marginTop: 2 }}>
                      {item.spec}
                    </div>
                  </div>
                  <p style={{ fontSize: 12.5, color: "var(--text-2)", lineHeight: 1.55 }}>
                    {item.note}
                  </p>
                </div>

                <a className="dl-btn" href={item.url}>
                  <Download size={13.5} />
                  <span>下载 {item.fileName.split(".").pop()?.toUpperCase()}</span>
                </a>
              </div>
            );
          })}
        </div>

        <div
          style={{
            marginTop: 16,
            display: "flex",
            justifyContent: "space-between",
            flexWrap: "wrap",
            gap: 10,
            fontSize: 12,
            color: "var(--text-3)",
          }}
        >
          <span>开源构建 · 无广告、无后台遥测、默认直连。</span>
          <a
            href="https://github.com/PineappleEater/FastDesk/releases"
            target="_blank"
            rel="noreferrer"
            style={{ color: "var(--text-1)", textDecoration: "none", display: "inline-flex", alignItems: "center", gap: 4 }}
          >
            <span>查看全部发布版本与 SHA256</span>
            <ExternalLink size={11.5} />
          </a>
        </div>
      </div>
    </section>
  );
}
