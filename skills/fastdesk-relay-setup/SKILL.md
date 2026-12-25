---
name: fastdesk-relay-setup
description: Turn any Linux VPS (Ubuntu/Debian/Rocky/Alibaba/Tencent/AWS/Oracle/Vultr) into a private, zero-knowledge FastDesk relay + blinded rendezvous server (`fastdesk-server`), or inspect quota/logs or cleanly uninstall it. Use whenever a user asks to deploy a FastDesk relay server on their own VPS, troubleshoot relay connectivity/ports, add access tokens/quotas, or generate a `fastdesk://relay?data=...` one-click import URI.
---

# FastDesk 私有中继部署（`fastdesk-relay-setup`）

> FastDesk 优先直连，默认启用深圳（阿里云）公共盲中继 `http://39.108.69.118:3340` 和盲信令服务 `http://39.108.69.118:3341`。需要自主管理中继或为难以直连的网络提供备用路径时，可用本技能部署私有节点。
> **零知识保证**：中继只转发密文房间号（BLAKE3 盲化哈希）和端到端加密 QUIC 包；服务器管理员看不到任何明文主机名、画面或剪贴板内容。

## 0. 安全与资源红线

1. **所有 `ssh`/`scp` 必须带 `-o ConnectTimeout=5`**，绝不长期阻塞等待。
2. **禁止在 `<= 1 GB` 内存的小鸡 VPS 上本机编译 Rust (`cargo build`)**，否则会 OOM 卡死整个实例（若VPS 上已跑有代理/博客/Docker 服务会直接连带崩溃）。优先方案：
   - 方案 A：下载 GitHub Releases 预编译二进制 `fastdesk-server-linux-x64`（或 `aarch64`）；
   - 方案 B：在本机（Mac/Linux 工作站）用 `cross` 或 `cargo build --release -p fastdesk-relay-server --target x86_64-unknown-linux-musl` 编好上传；
   - 方案 C：仅当用户明确确认目标机器空闲内存 `>= 2 GB` 时才可在远端构建。
3. **不破坏现有服务**：安装前必须先检测目标端口（默认 Relay `:3340`、Rendezvous `:3341`）是否被现有进程（如 `nginx`、`caddy`、`xray`、`derper`、`docker`）占用；被占就换端口，绝不杀现有服务。
4. **Systemd 资源硬限**：固定写 `MemoryMax=128M` 和 `TasksMax=64`，保证不抢占同机其他服务的内存。

## 1. 部署前检查（Preflight）

先收集目标机器信息：
- SSH 目标（如 `ubuntu@203.0.113.10`）与密钥路径（或 SSH config 别名）
- 期望端口：默认 Relay `3340`、Rendezvous `3341`（可按需修改）
- 可选域名：若用户有域名并想启用 HTTPS/TLS（例如 `relay.example.com` + `rv.example.com`），配合 Caddy 自动签发 Let's Encrypt 证书；无域名时使用 `http://<公网IP>:3340` 与 `http://<公网IP>:3341`（仍为 iroh QUIC + AEAD 端到端加密）。
- 访问控制：`require_invite`（默认 `false` 仅自用私服可不设令牌；若想限制仅授权好友可用，设 `require_invite = true` 并生成随机访问令牌 + 每月流量配额 `monthly_quota_gb`）。

检查命令（非破坏性，只读）：
```bash
ssh -o ConnectTimeout=5 <SSH_ARGS> "<HOST>" '
  uname -m
  free -m
  df -h / /etc
  (ss -ltnup 2>/dev/null || netstat -lntu) | grep -E ":(3340|3341)\b" || echo "PORTS_FREE"
'
```

## 2. 一键部署脚本

优先直接运行本 skill 附带的可参数化脚本 [`scripts/setup-relay.sh`](scripts/setup-relay.sh)：

```bash
bash scripts/setup-relay.sh \
  --host ubuntu@<SERVER_IP> \
  --key ~/.ssh/<KEY.pem> \
  --port-relay 3340 \
  --port-rv 3341 \
  --region "hk-vps" \
  --quota-gb 50 \
  --max-mbps 25 \
  --require-token false
```

参数说明：
- `--host`（必填）：`user@ip` 或 `~/.ssh/config` 主机名
- `--key`（可选）：私钥路径
- `--bin`（可选）：本地预编译的 Linux `fastdesk-server` 二进制路径；未传时尝试从 GitHub Releases 自动下载对应架构（`x86_64` / `aarch64`），下载失败则检查远端是否有 `>= 2 GB` 内存决定是否允许源码构建
- `--domain`（可选）：若指定域名（需已 A 记录指向该 VPS），自动配置并输出 HTTPS 地址提示（可配 Caddy 反代 `:3340` / `:3341`）
- `--require-token true|false`（默认 `false`）：开启时自动生成高强度随机访问令牌并写入 `/etc/fastdesk/server.toml`
- `--uninstall`：停止并卸载 `fastdesk-server.service`、二进制与配置（完全干净退出）

脚本完成 `/etc/fastdesk/server.toml` 与 `/etc/systemd/system/fastdesk-server.service` 安装并启动后，会自动：
1. 本机及外网探测 `/health`；
2. 校验无误后直接打印一条 **`fastdesk://relay?data=...` 一键导入链接**。

## 3. 云厂商防火墙与本地放行清单

如果本地 `/health` 正常但公网 `curl http://<IP>:3341/health` 超时，需要放通以下端口（或告知用户操作路径）。UDP `3340` 是中继的 UDP 通道，不放行也能用，但线路丢包时画面会卡：

- **服务器本机 UFW / firewalld**：
  - `sudo ufw allow 3340 && sudo ufw allow 3341/tcp`（若启用了 UFW）
- **云控制台安全组 / 防火墙**：
  - **AWS Lightsail**：Instance → Networking → IPv4 Firewall → Add rule（TCP `3340`、TCP `3341`、UDP `3340`）
  - **阿里云 / 腾讯云轻量**：防火墙 / 安全组 → 添加规则 → 协议 TCP，端口 `3340`、`3341`；再加一条协议 UDP，端口 `3340`
  - **Oracle Cloud (OCI)**：VCN Security List 放行 Ingress `3340, 3341` **且** Ubuntu 节点清掉默认 `iptables REJECT`
  - **带域名 HTTPS（Caddy 反代）**：只需放行 `80/tcp` 与 `443/tcp`，无需暴露 `3340/3341`

## 4. 生成给用户的客户端导入配置

若手动修改了 `/etc/fastdesk/server.toml`，可用一段零依赖 Python 生成客户端一键导入链接：

```bash
python3 - << 'PY'
import base64, json
payload = {
    "v": 1,
    "relay_url": "http://<IP>:3340",        # 或 https://relay.example.com
    "rendezvous_url": "http://<IP>:3341",   # 或 https://rv.example.com
    "access_token": "",                     # 若 require_invite = true 填对应 token
    "region_label": "custom"
}
raw = json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode()
b64 = base64.urlsafe_b64encode(raw).decode().rstrip("=")
print(f"fastdesk://relay?data={b64}")
PY
```

在 FastDesk 桌面端打开**工作区 → 自建中继服务器（可选）**，粘贴 `fastdesk://relay?data=...` 并导入。导入保留工作区密钥与原有节点，并关闭「仅点对点直连」。如需指定私有节点，请手动选中该节点、停用公共节点，并核对「信令发现地址」。地址留空时使用公共信令服务。自动模式下，候选节点全部不可达时仍可回退到 `iroh` 默认中继。

## 5. 日常运维：查配额、查日志、卸载

- **健康状态与配置确认**：`curl -s --max-time 5 http://<IP>:<PORT_RV>/health`
- **查看某令牌本月流量消耗**：`curl -s --max-time 5 -H "X-Invite-Code: <TOKEN>" "http://<IP>:<PORT_RV>/v1/quota"`
- **实时日志**：`ssh -o ConnectTimeout=5 <HOST> "journalctl -u fastdesk-server -n 50 --no-pager"`
- **完整卸载**：`bash scripts/setup-relay.sh --host <HOST> [--key <KEY>] --uninstall`
