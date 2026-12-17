# FastDesk 分支导航

2026-12-16 的本地分支清单。此次迁移以 `origin/main` 的 `88676fb`（v0.3.13）为起点。分支名称会保留早期任务的编号，判断功能是否合入请以 Git 历史和实际文件为准。

## 开发入口

| 分支 | 用途 |
| --- | --- |
| `main` | 集成和发布基线。同步远端后用 `origin/main` 核对已发布的源码。 |
| `codex/next-gen` | 下一代功能的集成分支。包含 T0-1 协议兼容、T0-2 原生窗口接口、调研与交互原型。Track 1 从这里开始。 |
| `codex/p1-mobile-experience` | P1 联调的原始提交 `5c456d9`，供追溯。 |
| `codex/backup-p1-before-next-gen-20261216` | 迁移前的本地快照 `00ca3b6`，包含当时尚未提交的代码和资料。按需用 `git show` 查找单个文件。 |

在 `codex/next-gen` 中先读 `docs/DEVELOPMENT_GUIDE_NEXT_GEN.md` 和 `docs/ARCHITECTURE.md`。核心能力和移动交互调研在 `docs/research/`，可运行的交互原型在 `apps/mobile/ux-prototypes/`。旧分支的 P1、P2、P3 编号与新指南的 Track 编号属于不同计划。

## 专题分支

下表按工作内容分组。省略前缀的分支均位于 `codex/` 下。部分分支只在开发者本地存在。

| 分支 | 工作内容 |
| --- | --- |
| `fastdesk-design` | 设计验收快照 |
| `p0-core-datagrams` | Core 数据报、分片重组和 NACK 回归 |
| `p0-mobile-gestures`、`p0-stream-regressions` | 移动手势、快捷栏收起和远端输入隔离 |
| `p1-desktop-queue`、`p1-queue-abr` | 桌面解码队列观测和自适应码率 |
| `p1-mobile-devices`、`p1-mobile-stream` | 移动设备页、配对和串流交互 |
| `agy/p2-build-docs-hygiene`、`p2-integration` | 构建环境、文档和 P2 联调 |
| `p2-android-release`、`p2-android-session` | Android 发布校验和会话生命周期 |
| `p2-capsule`、`p2-desktop-displays`、`p2-display-keys` | 显示器选择、切换确认和快捷键 |
| `p2-clipboard`、`p2-mobile-clipboard` | 移动剪贴板同步与兼容回退 |
| `p2-mobile-guidelines`、`p2-mobile-links` | 移动界面适配和深度链接 |
| `p2-mac-display`、`p2-win-mf` | macOS 显示器探测和 Windows 硬件编码 |
| `p2-relay-meter`、`p2-relay-usage` | 中继用量、归属与配额 |
| `p3-abr`、`p3-telemetry`、`p3-route-watch` | 码率、链路观测与路径切换 |
| `p3-compatibility`、`p3-loopback-check` | 工作区密钥兼容向量与 Core 回环验证 |
| `p3-stream-health`、`p3-weak-network` | 串流恢复和弱网测试 |
| `p3-manifest`、`p3-release-delta` | 发布清单签名和增量更新实验 |

## 开始新任务前

先用 `git status --short --branch` 确认工作区，再运行以下命令检查基线。

```sh
git fetch origin main
git rev-list --left-right --count origin/main...HEAD
git log --oneline origin/main..HEAD
```

第一列是仅远端主线包含的提交数，第二列是仅当前分支包含的提交数。第一列非零时，先检查主线新增的内容和本地改动的交集。跨工作区协议变更需同时验证根工作区与 `apps/mobile/rust-core`，并保留旧客户端的握手和扫码测试。
