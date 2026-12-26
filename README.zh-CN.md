<div align="center">

# Palveni Push

**轻量自托管的多渠道消息推送网关：本地端到端加密投递至 JotBy，同时支持微信龙虾扫码直连、OpenClaw 网关、企业微信、钉钉、飞书、Telegram、Bark 及 NAS 常用 Webhook 预置模板。**

[English](README.md) | 简体中文

</div>

Palveni Push 是一个面向 NAS 与家庭实验室的单二进制、零外部依赖消息网关。它统一接收 **MoviePilot**、**NASTool**、**青龙面板**、**qBittorrent**、**Uptime Kuma**、**Alertmanager**、**GitHub** 等工具发出的普通明文 Webhook，在你的 NAS 本地完成 **JotBy `WebsiteEnvelope v1` 端到端加密**（`P-256 ECDH + HKDF-SHA256 + AES-256-GCM`），并通过内嵌中英双语可视化控制台一键分发至 12 类消息渠道。

## 核心特性

- **JotBy 本地零知识端到端加密**：网关在 NAS 本地用 `#<公钥>` 将明文刷流日报或系统告警加密为 `{"box": "..."}` 密文信封后再投递至 `push.palveni.com`。公钥不会随 HTTP 请求发出，中转站全程无法获知任何明文内容；针对超长日报内置 UTF-8 安全字节截断，确保严格满足 `2500 bytes` 协议上限。
- **内置 12 类主流推送出口**：
  - **JotBy 加密推送**（`WebsiteEnvelope v1`）
  - **微信龙虾（扫码直连 ClawBot）**（控制台直接生成内嵌矢量 SVG 二维码，后台自动维持 iLink `getupdates` 长轮询并实时追踪 24 小时 `context_token` 有效期）
  - **OpenClaw 龙虾网关**（对接已有 OpenClaw `/hooks/agent` `deliver: true`）
  - **企业微信群机器人** & **企业微信自建应用**（自动缓存与刷新 `access_token`，支持自定义代理域名）
  - **钉钉群机器人**（支持 `SEC...` `HMAC-SHA256` 加签）
  - **飞书群机器人**（支持按级别着色的交互卡片与 `HMAC-SHA256` 签名校验）
  - **Telegram Bot**（支持反代域名）、**Bark (iOS)**、**Server酱**（自动识别 Turbo 与 Server酱³）、**ntfy**、**自定义出站 Webhook**
- **NAS 场景开箱即用**：内置 **MoviePilot**、**NASTool**、**青龙面板**、**qBittorrent**、**Uptime Kuma**、**Alertmanager / Grafana**、**GitHub / Gitea** 与 **Bark 风格 GET URL** 解析器；新建来源后自动给出可一键复制的 Webhook URL、JSON 模板与 `curl` 调试命令，并支持一键「模拟推送」。
- **默认局域网管理安全边界**：内嵌 Web 控制台与 `/api/*` 默认仅响应本机、局域网与 Tailscale/CGNAT 地址（含首次一次性初始化码、`Argon2id` 密码哈希、无 Cookie 的 Bearer 会话、`X-Palveni-Request` CSRF 防护与单 IP 暴力破解限流），而入站 `/hook/<token>` 保持独立可访问。
- **单静态二进制与原生 NAS 安装包**：提供独立二进制（`palveni-push` / `palp`）、多架构 Docker 镜像、**飞牛 fnOS `.fpk`**、**群晖 DSM 7 `.spk`**、macOS 通用包与 Windows 便携包。

## 快速部署

### 1. Docker Compose 部署

```yaml
services:
  palveni-push:
    image: palveni/palveni-push:latest
    # GitHub 镜像源：ghcr.io/chenqi92/palveni-push:latest
    container_name: palveni-push
    restart: unless-stopped
    ports:
      - "7280:7280"
    volumes:
      - ./data:/data
```

启动并查看首次一次性初始化码：

```sh
docker compose up -d
docker logs palveni-push
```

在局域网浏览器打开 `http://<NAS内网IP>:7280`，输入初始化码并设置管理员密码即可开始配置。

### 2. 飞牛 fnOS（`.fpk`）与群晖 DSM 7（`.spk`）

在 Releases 下载对应架构的 `palvenipush_<版本>_<x86|arm>.fpk` 或 `PalveniPush-<x86_64|armv8>-<版本>.spk`，在飞牛应用中心或群晖套件中心选择「手动安装」。如需查看初始化码，可在 SSH 执行 `sudo palp setup-code`。

### 3. 命令行直推（无须启动常驻服务也可单独作为加密推送 CLI）

```sh
# 启动网关与 Web 控制台（默认监听 0.0.0.0:7280）
./palveni-push serve

# 查看一次性初始化码或运行状态
./palp setup-code
./palp status

# 脚本无状态直推 JotBy（无需运行服务端）
JOTBY_PUSH_URL='https://push.palveni.com/p/...#...' \
  ./palp send --title "今日刷流汇总" --body "总上传 280 GB · 分享率正常" --source "MoviePilot"
```

## MoviePilot / NASTool 刷流通知三步接入

1. 在 JotBy（「普通区 › 消息 › 左上角推送设置」）或 [Palveni 个人中心 › 消息推送](https://palveni.com/zh-hans/account?tab=push) 新建独立渠道并复制完整地址（包含 `#` 及其后全部字符）。
2. 在 **Palveni Push › 推送渠道** 点击「添加渠道」，选择 **JotBy 加密推送** 粘贴地址保存（也可同时添加微信龙虾、企业微信、钉钉等渠道）。
3. 在 **Palveni Push › 接入来源** 点击「添加来源」，模板选 **MoviePilot** 或 **NASTool**，保存后直接复制弹出的 `POST` Webhook 地址与 JSON 请求体模板填入 MoviePilot / NASTool 自定义 Webhook，点「模拟推送」即可立即验收。

## 源码构建与测试

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --no-fail-fast
```

## 开源许可

[MIT](LICENSE)
