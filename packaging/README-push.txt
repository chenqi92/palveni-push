Palveni Push — Self-Hosted Multi-Channel Notification Gateway
=============================================================

Quick start:
  1. Run `./palveni-push serve` (listens on http://0.0.0.0:7280 by default).
  2. Copy the one-time setup code printed in the startup log (or run `./palp setup-code`).
  3. Open http://127.0.0.1:7280 (or http://<NAS-LAN-IP>:7280) on your local network to set
     the admin password, add channels (JotBy E2EE Push, WeChat ClawBot, WeCom, DingTalk,
     Feishu, Telegram, Bark, ServerChan, ntfy, Webhook), and create webhook sources for
     MoviePilot, NASTool, QingLong, qBittorrent, Uptime Kuma or GitHub.

CLI usage:
  ./palp status
  ./palp setup-code
  ./palp send --title "Daily Report" --body "All tasks succeeded"

Repository & docs:
  https://github.com/chenqi92/palveni-push
