# 工作区密钥派生兼容性评估

本评估以 FastDesk `88676fb` 为基线，对应[架构路线图中的 KDF v2 提案](ARCHITECTURE_ROADMAP.md#升级-5跨端与工程分发)。本次交付锁定现有 v1 的跨端派生输出，记录候选方案和验收条件。Argon2id 参数、发布版互操作和回滚实测仍待后续实现验证。

## v1 基线

桌面和 Sidecar 共用 [`fastdesk-p2p::crypto::derive_workspace_keys`](../crates/p2p/src/crypto.rs)，Android 与 iOS 使用移动 Rust 核心的 [`WorkspaceKeys::from_passphrase`](../apps/mobile/rust-core/src/crypto.rs)。两份实现都先用 Rust `str::trim` 去掉首尾 Unicode 空白，并拒绝空输入。口令的大小写、内部空白和 Unicode 编码原样参与派生。

PBKDF2-HMAC-SHA256 使用固定盐 `fastdesk-zk-workspace-v1` 和 100,000 次迭代，生成 64 字节中间值。BLAKE3 `derive_key` 将其派生为三项各 32 字节的输出。

| 用途 | BLAKE3 上下文 | 使用位置 |
| --- | --- | --- |
| 发现命名空间 | `fastdesk/v1/namespace` | 输出编码为小写十六进制。mDNS 使用其前 16 个字符，信令按完整命名空间分房间。[mDNS](../crates/p2p/src/lan.rs) · [信令](../crates/p2p/src/rendezvous.rs) |
| 设备元数据 | `fastdesk/v1/meta` | 加解密 LAN 公告和盲化信令中的设备元数据。[桌面加密](../crates/p2p/src/crypto.rs) · [移动发现](../apps/mobile/rust-core/src/lan_mdns.rs) |
| 隧道鉴权 | `fastdesk/v1/tunnel-auth` | P2P 隧道与 FastDesk Core 握手所用的 HMAC 密钥。[P2P 隧道](../crates/p2p/src/tunnel.rs) · [Core 会话](../crates/core-proto/src/session.rs) |

[桌面测试](../crates/p2p/tests/workspace_kdf_v1.rs)与[移动测试](../apps/mobile/rust-core/tests/workspace_kdf_v1.rs)调用各自生产派生入口，读取同一组[固定测试向量](../apps/mobile/rust-core/tests/support/workspace_kdf_v1.rs)。向量使用两条合成口令，包含内部空格和非 ASCII 字符，检查首尾空白等价及空输入拒绝。预期值为 ASCII 命名空间 ID 和两个二进制密钥各自的 SHA-256 指纹。指纹由 Python `hashlib.pbkdf2_hmac` 和单独调用的 BLAKE3 `derive_key` 生成。

从仓库根目录运行这两个测试。

```sh
cargo test -p fastdesk-p2p --test workspace_kdf_v1
cargo test --manifest-path apps/mobile/rust-core/Cargo.toml --test workspace_kdf_v1
```

## 升级会触及的兼容边界

- **发现与授权绑定同一派生版本。** v2 若重新派生三项输出，旧端将继续在原 mDNS 命名空间和信令房间查找设备。已保存的设备地址可能绕过发现，但仍需通过隧道/Core 鉴权。只切换信令房间、只变更密钥或只升级其中一个角色都会留下无法互通的组合。
- **邀请格式与 KDF 版本需要各自定义。** 现行桌面生成 `fastdesk://join` 的 `v: 1` 载荷，导入时读取口令却没有校验载荷版本。移动端在 `parse_qr_uri` 明确拒绝 `v != 1`。把同一载荷改成 `v: 2` 会让旧移动端报错，并使旧桌面接受后仍按 v1 派生。v2 专用邀请需要使用经实际旧二进制验证会拒绝的格式，拒绝时也要核对配置与已知设备是否被覆盖。[桌面邀请入口](../apps/desktop/src-tauri/src/main.rs) · [桌面载荷解析](../crates/p2p/src/crypto.rs) · [移动载荷解析](../apps/mobile/rust-core/src/crypto.rs)
- **版本选择须贯通配置与进程。** 桌面 `WorkspaceConfig` 和 Sidecar 的工作区配置均没有 KDF 版本字段。移动核心的发现、配对和建连入口以口令派生。后续方案需要分别验证桌面应用、Sidecar 与 iOS/Android 调用链在同一工作区选用相同版本，并覆盖旧配置、持久化、重启和恢复。[桌面配置](../crates/proto/src/lib.rs) · [Sidecar](../crates/sidecar/src/main.rs) · [移动核心](../apps/mobile/rust-core/src/core_client.rs)

## 候选方案

| 方案 | 兼容性与成本 | 评估结论 |
| --- | --- | --- |
| 在现有口令上原位替换 v1 | 单端升级即可切断发现和连接。旧邀请也无法表明应使用哪版派生。 | 排除。 |
| 为工作区显式选择 v1 或 v2 | 缺少版本的旧配置与旧邀请沿用 v1，新旧端可以分批升级。启用 v2 需要全体支持，并以独立邀请和新生成的口令重新加入。 | 推荐先保留 v1 互通，再用独立 v2 工作区验证全链路。 |
| 同时发布 v1 和 v2 | 可在逐台迁移期间连接旧端。需处理双重发现、设备去重、两套鉴权、旧权限边界和退出清理。复用同一口令时，曾经暴露的 v1 命名空间仍可用于检验口令猜测。 | 仅在确需并行过渡且实现了独立凭据和明确退出条件时评估。v2-only 不接受 v1 自动回退。 |

如果继续实现 v2，应先锁定并评审参数版本、盐的来源和分发、输出编码及鉴权版本绑定。分别在最低支持的桌面和移动设备上测量单次派生与并行导入的耗时、峰值内存。确定参数后，再用固定向量验证跨端实现一致。

## 互操作与回滚验收矩阵

每次执行记录旧端和候选端的版本、提交、平台，以及使用的工作区与邀请版本。旧端覆盖实际发布版桌面和移动客户端。被控端覆盖 macOS 与 Windows 及其 Sidecar，主控端覆盖桌面、iOS 和 Android。正向用例分别验证加密 mDNS 发现、信令发现、已保存端点直拨及经中继的隧道鉴权，负向用例另测直拨以避免只证明没有发现设备。

| 场景 | 通过条件 |
| --- | --- |
| 旧主控 → 旧被控，v1 | 建立基线。旧邀请可导入，发现、鉴权和会话均成功。 |
| 新主控 → 旧被控、旧主控 → 新被控，v1 | 现有配置及旧邀请继续可用。首次打开和重启后均使用 v1，发现、鉴权和会话通过。 |
| 两端均为新版本，v1 与 v2 分别测试 | 两版各自可发现并连接同版被控。v2 重启后仍使用 v2，其他工作区或版本的身份不能借已知地址通过鉴权。 |
| 旧端导入 v2-only 邀请 | 旧桌面与旧移动均显式拒绝。原口令、信令、中继设置和已知设备无变化。 |
| v2-only 端与 v1 端双向尝试，或候选端读取未知版本 | 不接受错误版本的元数据或握手，不静默退回 v1，不覆盖旧配置。 |
| 兼容版本升级失败或被中断 | 在持久化各阶段中断并重启。进程只看到完整旧配置或完整新配置，且能用保留的 v1 配置恢复发现和鉴权。 |
| 已启用 v2 后回滚 | 停用候选版本并退出 v2。以权限受限的迁移前备份原子恢复桌面、Sidecar 或移动端的 v1 配置与成员记录，再运行实际旧版二进制并重测旧邀请、发现、鉴权和会话。v2-only 新建工作区没有原 v1 配置，回滚后只能重新建立 v1 工作区并发出新邀请。 |

固定向量通过只证明 v1 派生保持一致。矩阵通过需要实际旧版与候选版二进制完成互操作和回滚演练。
