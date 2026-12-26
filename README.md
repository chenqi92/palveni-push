<div align="center">

# Palveni Push

**Self-hosted multi-channel notification gateway with end-to-end encrypted JotBy delivery, WeChat ClawBot QR pairing, OpenClaw, WeCom, DingTalk, Feishu and NAS webhook presets.**

English | [简体中文](README.zh-CN.md)

</div>

Palveni Push is a single-binary, zero-dependency notification gateway built for NAS and home-lab environments. It accepts plaintext webhooks from tools such as **MoviePilot**, **NASTool**, **QingLong**, **qBittorrent**, **Uptime Kuma**, **Alertmanager** and **GitHub**, seals messages locally with **JotBy `WebsiteEnvelope v1` end-to-end encryption** (`P-256 ECDH + HKDF-SHA256 + AES-256-GCM`), and fans out notifications across 12 channels through a built-in bilingual web console.

## Highlights

- **Local zero-knowledge JotBy encryption.** Your NAS encrypts plaintext notifications locally using the `#<publicKey>` fragment before sending ciphertext `{"box": "..."}` to `push.palveni.com`. Neither the relay nor third parties ever see your message content or recipient public key.
- **12 outbound channels out of the box.**
  - **JotBy E2EE Push** (`WebsiteEnvelope v1`, automatic UTF-8 safe clipping for oversized daily logs)
  - **WeChat ClawBot (QR Direct)** (built-in inline SVG QR pairing via Tencent iLink, background `getupdates` long-polling and 24-hour `context_token` tracking)
  - **OpenClaw Gateway** (`/hooks/agent` with `deliver: true`)
  - **WeCom Group Bot** & **WeCom Custom App** (automatic `access_token` caching, `42001` refresh and custom proxy support)
  - **DingTalk Group Bot** (optional `SEC...` `HMAC-SHA256` signing)
  - **Feishu / Lark Group Bot** (interactive color-coded cards & optional `HMAC-SHA256` signing)
  - **Telegram Bot**, **Bark (iOS)**, **ServerChan** (Turbo & v3), **ntfy**, and **Custom Outbound Webhook**
- **NAS-ready inbound presets.** Dedicated normalizers and one-click JSON template generators for **MoviePilot**, **NASTool**, **QingLong**, **qBittorrent**, **Uptime Kuma**, **Alertmanager / Grafana**, **GitHub / Gitea** and **Bark-style GET/POST URLs**.
- **LAN-only admin perimeter by default.** The embedded web console and `/api/*` answer only on loopback, RFC1918 LAN and Tailscale/CGNAT addresses (protected by a one-time setup code, Argon2id password, Bearer token sessions, `X-Palveni-Request` CSRF guard and per-IP rate limiting), while `/hook/<token>` remains available for webhook ingestion.
- **Single binary & native NAS packages.** Ships as a standalone binary (`palveni-push` / `palp`), multi-arch Docker image, **fnOS `.fpk`**, **Synology DSM 7 `.spk`**, macOS universal archive and Windows portable archive.

## Architecture

```mermaid
flowchart LR
    subgraph Sources["Inbound Sources (/hook/:token)"]
        MP["MoviePilot / NASTool"]
        QL["QingLong / qBittorrent"]
        OPS["GitHub / Uptime Kuma / Alertmanager"]
    end
    subgraph Node["Palveni Push (LAN / NAS)"]
        NORM["Payload Normalizer & Filter"]
        E2EE["Local P-256 ECDH + AES-256-GCM"]
        FAN["Concurrent Fan-Out & SQLite Log"]
        NORM --> FAN
        FAN --> E2EE
    end
    subgraph Targets["Outbound Channels"]
        JB["JotBy (via push.palveni.com)"]
        WX["WeChat ClawBot / OpenClaw"]
        IM["WeCom / DingTalk / Feishu"]
        PUSH["Telegram / Bark / ServerChan / ntfy"]
    end
    MP & QL & OPS --> NORM
    E2EE -->|"Ciphertext {box} only"| JB
    FAN --> WX & IM & PUSH
```

## Quick Start

### 1. Docker Compose

```yaml
services:
  palveni-push:
    image: palveni/palveni-push:latest
    # Mirror: ghcr.io/chenqi92/palveni-push:latest
    container_name: palveni-push
    restart: unless-stopped
    ports:
      - "7280:7280"
    volumes:
      - ./data:/data
```

Start the container and read the one-time setup code:

```sh
docker compose up -d
docker logs palveni-push
```

Open `http://<NAS-LAN-IP>:7280` on your home network, enter the setup code to set your administrator password, add your channels, and create a webhook source.

### 2. fnOS (`.fpk`) & Synology DSM 7 (`.spk`)

Download `palvenipush_<version>_<x86|arm>.fpk` (fnOS) or `PalveniPush-<x86_64|armv8>-<version>.spk` (Synology DSM 7) from Releases and choose **Manual Install** in App Center / Package Center. Run `sudo palp setup-code` over SSH if you need the initial setup code.

### 3. Standalone Binary & CLI

```sh
# Start server on 0.0.0.0:7280
./palveni-push serve

# Print or reset the one-time web console setup code
./palp setup-code

# Stateless direct JotBy E2EE push from any script (no running server required)
JOTBY_PUSH_URL='https://push.palveni.com/p/...#...' \
  ./palp send --title "Daily Brush Summary" --body "Uploaded 280 GB" --source "MoviePilot"
```

## MoviePilot & NASTool Setup

1. In JotBy (**Regular › Messages › Push Setup**) or [Palveni Account › Push](https://palveni.com/account?tab=push), copy your full push address (including `#...`).
2. In **Palveni Push › Channels**, add a **JotBy E2EE Push** channel (and optionally WeChat ClawBot, WeCom, DingTalk, etc.).
3. In **Palveni Push › Sources**, create a **MoviePilot** or **NASTool** source, click **Setup Guide**, and copy the generated `POST` URL (`http://<NAS-IP>:7280/hook/ppk_...`) and JSON template into MoviePilot / NASTool's Custom Webhook notification settings.

## Building & Testing from Source

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --no-fail-fast
```

## License

[MIT](LICENSE)
