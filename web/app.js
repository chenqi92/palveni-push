(() => {
  'use strict';

  const $app = document.getElementById('app');
  const $modal = document.getElementById('modal-root');
  const $toasts = document.getElementById('toasts');
  const TOKEN_KEY = 'palveni.push.token';
  const LANG_KEY = 'palveni.push.lang';
  const THEME_KEY = 'palveni.push.theme';
  const BASE = location.pathname.replace(/[^/]*$/, '');

  let state = {
    lang: localStorage.getItem(LANG_KEY) || (navigator.language.startsWith('zh') ? 'zh' : 'en'),
    theme: localStorage.getItem(THEME_KEY) || '',
    tab: 'overview',
    auth: null,
    overview: null,
    channels: [],
    sources: [],
    deliveries: [],
    clawbotTimer: null,
  };

  if (state.theme) document.documentElement.dataset.theme = state.theme;

  const I18N = {
    zh: {
      overview: '概览',
      channels: '推送渠道',
      sources: '接入来源',
      deliveries: '投递记录',
      settings: '设置',
      setupTitle: '初始化控制台密码',
      loginTitle: '登录控制台',
      setupCode: '一次性初始化码（见启动日志或 palp setup-code）',
      password: '管理员密码',
      newPassword: '新密码（至少 8 位）',
      currentPassword: '当前密码',
      remember: '在此浏览器保持登录 7 天',
      setupBtn: '设置密码并进入',
      loginBtn: '登录',
      logout: '退出',
      activeChannels: '活跃渠道',
      activeSources: '接入来源',
      vol24h: '24 小时投递',
      successRate: '投递成功率',
      quickSend: '快捷发送',
      title: '标题',
      body: '内容',
      sendNow: '立即发送',
      allEnabled: '全部启用渠道',
      recentDeliveries: '最近投递',
      addChannel: '添加渠道',
      editChannel: '编辑渠道',
      addSource: '添加来源',
      editSource: '编辑来源',
      name: '名称',
      kind: '渠道类型',
      preset: '来源模板',
      routeTo: '分发渠道',
      titlePrefix: '标题前缀（可选）',
      keywordFilter: '关键词过滤（可选，逗号分隔）',
      hmacSecret: 'HMAC 签名密钥（可选）',
      rateLimit: '每分钟限流',
      enabled: '启用',
      save: '保存',
      cancel: '取消',
      close: '关闭',
      test: '发送测试',
      simulate: '模拟推送',
      guide: '接入配置',
      edit: '编辑',
      del: '删除',
      retry: '重试',
      copy: '复制',
      copied: '已复制',
      rotate: '轮换令牌',
      qrBind: '扫码绑定',
      qrScanPrompt: '使用微信扫一扫绑定 ClawBot，绑定后向机器人发送任意一条消息即可激活推送',
      qrConnected: '微信龙虾已连接',
      qrRefresh: '刷新二维码',
      qrDisconnect: '断开绑定',
      statusOk: '正常',
      statusFailed: '失败',
      statusIdle: '待命',
      statusPaused: '已停用',
      noChannels: '暂无推送渠道，点击右上角添加',
      noSources: '暂无接入来源，点击右上角添加 MoviePilot / NASTool 等入口',
      noDeliveries: '暂无投递记录',
      sentOk: '发送完成',
      saved: '已保存',
      deleted: '已删除',
      webhookUrl: 'Webhook 地址',
      bodyTemplate: '请求体模板 (JSON)',
      changePw: '修改管理员密码',
      updatePw: '更新密码',
    },
    en: {
      overview: 'Overview',
      channels: 'Channels',
      sources: 'Sources',
      deliveries: 'Deliveries',
      settings: 'Settings',
      setupTitle: 'Set Admin Password',
      loginTitle: 'Sign In',
      setupCode: 'One-time setup code (from startup log or palp setup-code)',
      password: 'Password',
      newPassword: 'New password (8+ characters)',
      currentPassword: 'Current password',
      remember: 'Keep me signed in for 7 days',
      setupBtn: 'Set Password & Sign In',
      loginBtn: 'Sign In',
      logout: 'Sign Out',
      activeChannels: 'Active Channels',
      activeSources: 'Active Sources',
      vol24h: '24h Deliveries',
      successRate: 'Success Rate',
      quickSend: 'Quick Send',
      title: 'Title',
      body: 'Message',
      sendNow: 'Send Now',
      allEnabled: 'All enabled channels',
      recentDeliveries: 'Recent Deliveries',
      addChannel: 'Add Channel',
      editChannel: 'Edit Channel',
      addSource: 'Add Source',
      editSource: 'Edit Source',
      name: 'Name',
      kind: 'Channel Type',
      preset: 'Source Preset',
      routeTo: 'Target Channels',
      titlePrefix: 'Title Prefix (optional)',
      keywordFilter: 'Keyword Filter (optional, comma-separated)',
      hmacSecret: 'HMAC Secret (optional)',
      rateLimit: 'Max / min',
      enabled: 'Enabled',
      save: 'Save',
      cancel: 'Cancel',
      close: 'Close',
      test: 'Test',
      simulate: 'Simulate',
      guide: 'Setup Guide',
      edit: 'Edit',
      del: 'Delete',
      retry: 'Retry',
      copy: 'Copy',
      copied: 'Copied',
      rotate: 'Rotate Token',
      qrBind: 'Scan QR',
      qrScanPrompt: 'Scan with WeChat to bind ClawBot, then send any message to the bot in WeChat to activate push',
      qrConnected: 'WeChat ClawBot Connected',
      qrRefresh: 'Refresh QR',
      qrDisconnect: 'Disconnect',
      statusOk: 'OK',
      statusFailed: 'Failed',
      statusIdle: 'Idle',
      statusPaused: 'Paused',
      noChannels: 'No channels configured yet.',
      noSources: 'No webhook sources yet.',
      noDeliveries: 'No deliveries recorded yet.',
      sentOk: 'Dispatched',
      saved: 'Saved',
      deleted: 'Deleted',
      webhookUrl: 'Webhook URL',
      bodyTemplate: 'JSON Payload Template',
      changePw: 'Change Admin Password',
      updatePw: 'Update Password',
    },
  };

  const CHANNEL_TYPES = [
    {
      kind: 'jotby',
      zh: 'JotBy 加密推送',
      en: 'JotBy E2EE Push',
      fields: [
        { key: 'address', zh: 'JotBy 完整接收地址（含 # 公钥）', en: 'Full JotBy Address (including #key)', placeholder: 'https://push.palveni.com/p/...#...', secret: true },
        { key: 'source', zh: '默认来源名（可选）', en: 'Source Label (optional)', placeholder: 'MoviePilot' },
      ],
    },
    {
      kind: 'clawbot',
      zh: '微信龙虾 (扫码直连)',
      en: 'WeChat ClawBot (QR)',
      fields: [
        { key: 'targetUserId', zh: '指定接收微信 ID（可选，留空发给最近活跃用户）', en: 'Target WeChat User ID (optional)', placeholder: '' },
      ],
    },
    {
      kind: 'openclaw',
      zh: 'OpenClaw 龙虾网关',
      en: 'OpenClaw Gateway',
      fields: [
        { key: 'gatewayUrl', zh: 'OpenClaw 网关地址', en: 'Gateway URL', placeholder: 'http://127.0.0.1:18789' },
        { key: 'hookToken', zh: 'Hooks Bearer Token', en: 'Hooks Bearer Token', placeholder: '', secret: true },
        { key: 'targetChannel', zh: '投递通道', en: 'Target Channel', placeholder: 'openclaw-weixin' },
        { key: 'targetTo', zh: '目标会话 / 用户（可选）', en: 'Target Recipient (optional)', placeholder: '' },
      ],
    },
    {
      kind: 'wecom_bot',
      zh: '企业微信群机器人',
      en: 'WeCom Group Bot',
      fields: [
        { key: 'webhookUrl', zh: '机器人 Webhook 地址', en: 'Webhook URL', placeholder: 'https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=...', secret: true },
        { key: 'msgType', zh: '格式 (markdown / text)', en: 'Format (markdown / text)', placeholder: 'markdown' },
      ],
    },
    {
      kind: 'wecom_app',
      zh: '企业微信自建应用',
      en: 'WeCom Custom App',
      fields: [
        { key: 'corpid', zh: '企业 ID (CorpID)', en: 'CorpID', placeholder: 'ww...' },
        { key: 'corpsecret', zh: '应用 Secret', en: 'App Secret', placeholder: '', secret: true },
        { key: 'agentid', zh: 'AgentId', en: 'AgentId', placeholder: '1000002' },
        { key: 'toUser', zh: '接收成员（默认 @all）', en: 'To User (default @all)', placeholder: '@all' },
        { key: 'baseUrl', zh: '自定义代理域名（可选）', en: 'API Proxy URL (optional)', placeholder: 'https://qyapi.weixin.qq.com' },
      ],
    },
    {
      kind: 'dingtalk_bot',
      zh: '钉钉群机器人',
      en: 'DingTalk Bot',
      fields: [
        { key: 'webhookUrl', zh: '机器人 Webhook 地址', en: 'Webhook URL', placeholder: 'https://oapi.dingtalk.com/robot/send?access_token=...', secret: true },
        { key: 'signSecret', zh: '加签密钥 SEC...（可选）', en: 'Sign Secret SEC... (optional)', placeholder: 'SEC...', secret: true },
      ],
    },
    {
      kind: 'feishu_bot',
      zh: '飞书群机器人',
      en: 'Feishu / Lark Bot',
      fields: [
        { key: 'webhookUrl', zh: '机器人 Webhook 地址', en: 'Webhook URL', placeholder: 'https://open.feishu.cn/open-apis/bot/v2/hook/...', secret: true },
        { key: 'signSecret', zh: '签名校验密钥（可选）', en: 'Sign Secret (optional)', placeholder: '', secret: true },
      ],
    },
    {
      kind: 'telegram',
      zh: 'Telegram Bot',
      en: 'Telegram Bot',
      fields: [
        { key: 'botToken', zh: 'Bot Token', en: 'Bot Token', placeholder: '123456:ABC-DEF...', secret: true },
        { key: 'chatId', zh: 'Chat ID', en: 'Chat ID', placeholder: '-1001234567890' },
        { key: 'baseUrl', zh: '自定义反代地址（可选）', en: 'Custom API Proxy (optional)', placeholder: 'https://api.telegram.org' },
      ],
    },
    {
      kind: 'bark',
      zh: 'Bark (iOS)',
      en: 'Bark (iOS)',
      fields: [
        { key: 'deviceKey', zh: '设备 Key', en: 'Device Key', placeholder: '', secret: true },
        { key: 'serverUrl', zh: '服务器地址（默认官方）', en: 'Server URL', placeholder: 'https://api.day.app' },
      ],
    },
    {
      kind: 'serverchan',
      zh: 'Server酱',
      en: 'ServerChan',
      fields: [
        { key: 'sendKey', zh: 'SendKey（兼容 Turbo 与 Server酱³）', en: 'SendKey', placeholder: 'SCT...', secret: true },
      ],
    },
    {
      kind: 'ntfy',
      zh: 'ntfy 推送',
      en: 'ntfy Push',
      fields: [
        { key: 'topic', zh: 'Topic 主题名', en: 'Topic', placeholder: 'my-nas-alerts' },
        { key: 'serverUrl', zh: '服务器地址', en: 'Server URL', placeholder: 'https://ntfy.sh' },
        { key: 'token', zh: '访问令牌（可选）', en: 'Access Token (optional)', placeholder: 'tk_...', secret: true },
      ],
    },
    {
      kind: 'webhook',
      zh: '自定义 Webhook',
      en: 'Custom Webhook',
      fields: [
        { key: 'url', zh: '目标 POST URL', en: 'Target POST URL', placeholder: 'https://example.com/hook' },
        { key: 'authToken', zh: 'Bearer Token（可选）', en: 'Bearer Token (optional)', placeholder: '', secret: true },
        { key: 'signSecret', zh: 'HMAC-SHA256 签名密钥（可选）', en: 'HMAC Secret (optional)', placeholder: '', secret: true },
      ],
    },
  ];

  const SOURCE_PRESETS = [
    { value: 'moviepilot', zh: 'MoviePilot（刷流 / 影音通知）', en: 'MoviePilot', template: '{\n  "title": "{{title}}",\n  "text": "{{text}}",\n  "source": "MoviePilot"\n}' },
    { value: 'nastool', zh: 'NASTool（刷流 / 媒体归档）', en: 'NASTool', template: '{\n  "title": "{title}",\n  "text": "{message}",\n  "source": "NASTool"\n}' },
    { value: 'qinglong', zh: '青龙面板（定时脚本）', en: 'QingLong Panel', template: '{\n  "title": "任务通知",\n  "content": "脚本执行完成"\n}' },
    { value: 'qbittorrent', zh: 'qBittorrent（下载完成）', en: 'qBittorrent', template: '{\n  "name": "%N",\n  "category": "%L",\n  "save_path": "%F"\n}' },
    { value: 'uptime_kuma', zh: 'Uptime Kuma（监控告警）', en: 'Uptime Kuma', template: 'Uptime Kuma 原生 Webhook 直接填入上方 URL 即可' },
    { value: 'alertmanager', zh: 'Alertmanager / Grafana', en: 'Alertmanager / Grafana', template: 'Alertmanager 原生 Webhook 直接填入上方 URL 即可' },
    { value: 'github', zh: 'GitHub / Gitea Webhook', en: 'GitHub / Gitea', template: '在仓库 Webhooks 中选择 Content type: application/json 并填入上方 URL' },
    { value: 'auto', zh: '通用 JSON / GET 自动识别', en: 'Generic Auto-Detect', template: '{\n  "title": "通知标题",\n  "body": "通知正文"\n}' },
  ];

  function t(key) {
    return (I18N[state.lang] && I18N[state.lang][key]) || I18N.en[key] || key;
  }

  function channelLabel(kind) {
    const found = CHANNEL_TYPES.find((c) => c.kind === kind);
    return found ? (state.lang === 'zh' ? found.zh : found.en) : kind;
  }

  function presetLabel(preset) {
    const found = SOURCE_PRESETS.find((p) => p.value === preset);
    return found ? (state.lang === 'zh' ? found.zh : found.en) : preset;
  }

  function getToken() {
    return sessionStorage.getItem(TOKEN_KEY) || localStorage.getItem(TOKEN_KEY) || '';
  }

  function saveToken(tok, remember) {
    sessionStorage.removeItem(TOKEN_KEY);
    localStorage.removeItem(TOKEN_KEY);
    if (!tok) return;
    if (remember) localStorage.setItem(TOKEN_KEY, tok);
    else sessionStorage.setItem(TOKEN_KEY, tok);
  }

  async function api(path, opts = {}) {
    const method = opts.method || 'GET';
    const headers = { Accept: 'application/json' };
    const tok = getToken();
    if (tok) headers.Authorization = 'Bearer ' + tok;
    if (method !== 'GET') headers['X-Palveni-Request'] = '1';
    let body;
    if (opts.body !== undefined) {
      headers['Content-Type'] = 'application/json';
      body = JSON.stringify(opts.body);
    }
    const url = path.startsWith('/') ? BASE + path.slice(1) : BASE + path;
    const res = await fetch(url, { method, headers, body, credentials: 'omit' });
    const data = await res.json().catch(() => ({}));
    if (res.status === 401 && !path.startsWith('/api/auth/')) {
      saveToken('', false);
      await refreshAuth();
      throw new Error(data.error || 'Unauthorized');
    }
    if (!res.ok) {
      throw new Error(data.error || 'HTTP ' + res.status);
    }
    return data;
  }

  function el(tag, attrs, ...children) {
    const node = document.createElement(tag);
    if (attrs) {
      for (const [k, v] of Object.entries(attrs)) {
        if (v === null || v === undefined || v === false) continue;
        if (k === 'class') node.className = v;
        else if (k.startsWith('on') && typeof v === 'function') {
          node.addEventListener(k.slice(2).toLowerCase(), v);
        } else if (v === true) node.setAttribute(k, '');
        else node.setAttribute(k, String(v));
      }
    }
    for (const child of children.flat()) {
      if (child === null || child === undefined || child === false) continue;
      node.appendChild(child instanceof Node ? child : document.createTextNode(String(child)));
    }
    return node;
  }

  function toast(msg, kind = 'good') {
    const item = el('div', { class: 'toast ' + kind }, msg);
    $toasts.appendChild(item);
    setTimeout(() => item.remove(), 3200);
  }

  async function copyText(val) {
    try {
      await navigator.clipboard.writeText(val);
      toast(t('copied'));
    } catch {
      toast(val, 'good');
    }
  }

  function toggleLang() {
    state.lang = state.lang === 'zh' ? 'en' : 'zh';
    localStorage.setItem(LANG_KEY, state.lang);
    render();
  }

  function toggleTheme() {
    const cur = document.documentElement.dataset.theme;
    const next = cur === 'light' ? 'dark' : 'light';
    document.documentElement.dataset.theme = next;
    state.theme = next;
    localStorage.setItem(THEME_KEY, next);
  }

  function formatTime(ms) {
    if (!ms) return '—';
    return new Date(ms).toLocaleString(state.lang === 'zh' ? 'zh-CN' : 'en-US', {
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
  }

  function baseOrigin() {
    return (state.auth && state.auth.publicUrl) || location.origin;
  }

  async function refreshAuth() {
    state.auth = await api('/api/auth/state');
    if (state.auth.authenticated) {
      await reloadData();
    }
    render();
  }

  async function reloadData() {
    const [ov, ch, sr, dl] = await Promise.all([
      api('/api/overview'),
      api('/api/channels'),
      api('/api/sources'),
      api('/api/deliveries?limit=120'),
    ]);
    state.overview = ov;
    state.channels = ch.items || [];
    state.sources = sr.items || [];
    state.deliveries = dl.items || [];
  }

  function closeModal() {
    if (state.clawbotTimer) {
      clearInterval(state.clawbotTimer);
      state.clawbotTimer = null;
    }
    $modal.replaceChildren();
  }

  function openModal(titleText, contentNode, footerNodes = []) {
    closeModal();
    const box = el(
      'div',
      { class: 'modal-backdrop', onClick: (e) => { if (e.target === e.currentTarget) closeModal(); } },
      el(
        'div',
        { class: 'modal', role: 'dialog', 'aria-modal': 'true' },
        el(
          'div',
          { class: 'modal-head' },
          el('h3', null, titleText),
          el('button', { class: 'btn sm', type: 'button', onClick: closeModal }, '✕')
        ),
        contentNode,
        footerNodes.length ? el('div', { class: 'modal-foot' }, footerNodes) : null
      )
    );
    $modal.appendChild(box);
  }

  function render() {
    $app.replaceChildren();
    if (!state.auth) return;
    if (!state.auth.authenticated) {
      $app.appendChild(renderAuthScreen());
      return;
    }
    $app.appendChild(renderShell());
  }

  function renderAuthScreen() {
    const isSetup = !state.auth.initialized;
    const codeInput = el('input', { type: 'text', placeholder: 'XXXX-XXXX-XXXX-XXXX', autocomplete: 'off' });
    const pwInput = el('input', {
      type: 'password',
      placeholder: isSetup ? t('newPassword') : t('password'),
      autocomplete: isSetup ? 'new-password' : 'current-password',
    });
    const remInput = el('input', { type: 'checkbox' });
    const errBox = el('div', { class: 'muted', style: 'color:var(--bad);min-height:20px;margin-bottom:8px;' });
    const submitBtn = el('button', { class: 'btn primary block', type: 'submit' }, isSetup ? t('setupBtn') : t('loginBtn'));

    const form = el(
      'form',
      {
        onSubmit: async (e) => {
          e.preventDefault();
          errBox.textContent = '';
          submitBtn.disabled = true;
          try {
            const path = isSetup ? '/api/auth/setup' : '/api/auth/login';
            const payload = isSetup
              ? { setupCode: codeInput.value, password: pwInput.value, remember: remInput.checked }
              : { password: pwInput.value, remember: remInput.checked };
            const r = await api(path, { method: 'POST', body: payload });
            saveToken(r.token, remInput.checked);
            await refreshAuth();
          } catch (err) {
            errBox.textContent = err.message;
          } finally {
            submitBtn.disabled = false;
          }
        },
      },
      isSetup ? el('div', { class: 'field' }, el('label', null, t('setupCode')), codeInput) : null,
      el('div', { class: 'field' }, el('label', null, isSetup ? t('newPassword') : t('password')), pwInput),
      el('label', { class: 'check-row' }, remInput, t('remember')),
      errBox,
      submitBtn
    );

    return el(
      'div',
      { class: 'login' },
      el(
        'div',
        { class: 'login-card' },
        el(
          'div',
          { class: 'login-top' },
          el(
            'div',
            { class: 'brand' },
            el('img', { class: 'brand-mark', src: 'icon.svg', alt: '' }),
            el('span', { class: 'brand-name' }, 'Palveni Push')
          ),
          el(
            'div',
            { class: 'actions' },
            el('button', { class: 'btn sm', type: 'button', onClick: toggleLang }, state.lang === 'zh' ? 'EN' : '中文'),
            el('button', { class: 'btn sm', type: 'button', onClick: toggleTheme }, '◐')
          )
        ),
        el('h2', { style: 'margin:0 0 18px;font-size:17px;' }, isSetup ? t('setupTitle') : t('loginTitle')),
        form
      )
    );
  }

  function renderShell() {
    const stats = (state.overview && state.overview.stats) || {
      enabledChannels: 0,
      totalChannels: 0,
      enabledSources: 0,
      totalSources: 0,
      deliveries24h: 0,
      succeeded24h: 0,
    };

    const navItem = (id, count) =>
      el(
        'button',
        {
          type: 'button',
          class: state.tab === id ? 'active' : '',
          onClick: () => {
            state.tab = id;
            render();
          },
        },
        el('span', null, t(id)),
        count !== undefined ? el('span', { class: 'badge' }, count) : null
      );

    const sidebar = el(
      'aside',
      { class: 'sidebar' },
      el(
        'div',
        { class: 'brand' },
        el('img', { class: 'brand-mark', src: 'icon.svg', alt: '' }),
        el(
          'div',
          null,
          el('div', { class: 'brand-name' }, 'Palveni Push'),
          el('div', { class: 'brand-ver' }, 'v' + (state.auth.version || '0.1.0'))
        )
      ),
      el(
        'nav',
        { class: 'nav' },
        navItem('overview'),
        navItem('channels', state.channels.length),
        navItem('sources', state.sources.length),
        navItem('deliveries', state.deliveries.length),
        navItem('settings')
      ),
      el(
        'div',
        { class: 'sidebar-foot' },
        el('button', { class: 'btn sm', type: 'button', onClick: toggleLang }, state.lang === 'zh' ? 'EN' : '中文'),
        el('button', { class: 'btn sm', type: 'button', onClick: toggleTheme }, '◐'),
        !state.auth.viaGateway
          ? el(
              'button',
              {
                class: 'btn sm',
                type: 'button',
                onClick: async () => {
                  await api('/api/auth/logout', { method: 'POST' }).catch(() => {});
                  saveToken('', false);
                  await refreshAuth();
                },
              },
              t('logout')
            )
          : null
      )
    );

    let page;
    if (state.tab === 'channels') page = renderChannelsTab();
    else if (state.tab === 'sources') page = renderSourcesTab();
    else if (state.tab === 'deliveries') page = renderDeliveriesTab();
    else if (state.tab === 'settings') page = renderSettingsTab();
    else page = renderOverviewTab(stats);

    return el('div', { class: 'shell' }, sidebar, el('main', { class: 'main' }, page));
  }

  function renderOverviewTab(stats) {
    const rate =
      stats.deliveries24h > 0
        ? Math.round((stats.succeeded24h / stats.deliveries24h) * 100) + '%'
        : '—';

    const kpis = el(
      'div',
      { class: 'grid stats' },
      statCard(t('activeChannels'), stats.enabledChannels, '/ ' + stats.totalChannels),
      statCard(t('activeSources'), stats.enabledSources, '/ ' + stats.totalSources),
      statCard(t('vol24h'), stats.deliveries24h),
      statCard(t('successRate'), rate)
    );

    const selectedIds = new Set();
    const pillsWrap = el('div', { class: 'check-pills', style: 'margin-bottom:12px;' });
    const rebuildPills = () => {
      pillsWrap.replaceChildren();
      const allBtn = el(
        'button',
        {
          type: 'button',
          class: 'check-pill' + (selectedIds.size === 0 ? ' on' : ''),
          onClick: () => {
            selectedIds.clear();
            rebuildPills();
          },
        },
        t('allEnabled')
      );
      pillsWrap.appendChild(allBtn);
      for (const item of state.channels) {
        const ch = item.channel;
        const on = selectedIds.has(ch.id);
        pillsWrap.appendChild(
          el(
            'button',
            {
              type: 'button',
              class: 'check-pill' + (on ? ' on' : ''),
              onClick: () => {
                if (on) selectedIds.delete(ch.id);
                else selectedIds.add(ch.id);
                rebuildPills();
              },
            },
            ch.name
          )
        );
      }
    };
    rebuildPills();

    const titleIn = el('input', { type: 'text', placeholder: 'MoviePilot 刷流日报' });
    const bodyIn = el('textarea', { placeholder: '今日上传 256 GB · 运行正常' });
    const sendBtn = el('button', { class: 'btn primary', type: 'submit' }, t('sendNow'));

    const quickForm = el(
      'form',
      {
        class: 'card',
        style: 'margin-bottom:18px;',
        onSubmit: async (e) => {
          e.preventDefault();
          if (!titleIn.value.trim() && !bodyIn.value.trim()) return;
          sendBtn.disabled = true;
          try {
            const r = await api('/api/send', {
              method: 'POST',
              body: {
                channelIds: [...selectedIds],
                title: titleIn.value,
                body: bodyIn.value,
              },
            });
            toast(`${t('sentOk')}: ${r.report.succeeded}/${r.report.matchedChannels}`);
            bodyIn.value = '';
            await reloadData();
            render();
          } catch (err) {
            toast(err.message, 'bad');
          } finally {
            sendBtn.disabled = false;
          }
        },
      },
      el(
        'div',
        { class: 'card-head' },
        el('h2', null, t('quickSend')),
        el(
          'div',
          { class: 'actions' },
          el('button', { class: 'btn sm', type: 'button', onClick: () => openChannelModal(null) }, '+ ' + t('addChannel')),
          el('button', { class: 'btn sm', type: 'button', onClick: () => openSourceModal(null) }, '+ ' + t('addSource'))
        )
      ),
      state.channels.length > 0 ? pillsWrap : null,
      el('div', { class: 'field' }, el('label', null, t('title')), titleIn),
      el('div', { class: 'field' }, el('label', null, t('body')), bodyIn),
      sendBtn
    );

    const recent = el(
      'div',
      { class: 'card' },
      el('div', { class: 'card-head' }, el('h2', null, t('recentDeliveries'))),
      renderDeliveryTable(state.deliveries.slice(0, 12))
    );

    return el(
      'div',
      null,
      el('div', { class: 'topbar' }, el('h1', null, t('overview'))),
      kpis,
      quickForm,
      recent
    );
  }

  function statCard(label, value, sub) {
    return el(
      'div',
      { class: 'card' },
      el('div', { class: 'stat-label' }, label),
      el('div', { class: 'stat-value' }, value, sub ? el('small', null, sub) : null)
    );
  }

  function renderChannelsTab() {
    const rows = state.channels.map(({ channel: ch, clawbot }) => {
      let statusNode;
      if (!ch.enabled) {
        statusNode = el('span', { class: 'pill' }, t('statusPaused'));
      } else if (ch.kind === 'clawbot') {
        const activeUser = clawbot && clawbot.users && clawbot.users.find((u) => u.tokenActive);
        if (clawbot && clawbot.status === 'connected' && activeUser) {
          const hrs = Math.max(1, Math.floor(activeUser.expiresInSecs / 3600));
          statusNode = el('span', { class: 'pill good' }, `${activeUser.nickname || 'WeChat'} · ${hrs}h`);
        } else if (clawbot && clawbot.status === 'connected') {
          statusNode = el('span', { class: 'pill warn' }, state.lang === 'zh' ? '待发消息激活' : 'Send msg to activate');
        } else {
          statusNode = el('span', { class: 'pill warn' }, state.lang === 'zh' ? '未扫码' : 'Unpaired');
        }
      } else if (ch.status === 'healthy') {
        statusNode = el('span', { class: 'pill good' }, t('statusOk'));
      } else if (ch.status === 'error') {
        statusNode = el('span', { class: 'pill bad', title: ch.lastError || '' }, t('statusFailed'));
      } else {
        statusNode = el('span', { class: 'pill info' }, t('statusIdle'));
      }

      return el(
        'tr',
        null,
        el('td', null, el('strong', null, ch.name)),
        el('td', null, el('span', { class: 'pill plain' }, channelLabel(ch.kind))),
        el('td', null, statusNode, ch.lastError ? el('div', { class: 'muted', style: 'color:var(--bad);margin-top:4px;' }, ch.lastError) : null),
        el(
          'td',
          { class: 'right' },
          el(
            'div',
            { class: 'actions', style: 'justify-content:flex-end;' },
            ch.kind === 'clawbot'
              ? el('button', { class: 'btn sm primary', type: 'button', onClick: () => openClawbotQrModal(ch) }, t('qrBind'))
              : null,
            el(
              'button',
              {
                class: 'btn sm',
                type: 'button',
                onClick: async (e) => {
                  e.currentTarget.disabled = true;
                  try {
                    const r = await api(`/api/channels/${ch.id}/test`, { method: 'POST', body: {} });
                    const d = r.report.deliveries[0];
                    if (d && d.outcome.ok) toast(t('sentOk'));
                    else toast((d && d.outcome.error) || 'Failed', 'bad');
                    await reloadData();
                    render();
                  } catch (err) {
                    toast(err.message, 'bad');
                  } finally {
                    e.currentTarget.disabled = false;
                  }
                },
              },
              t('test')
            ),
            el('button', { class: 'btn sm', type: 'button', onClick: () => openChannelModal(ch) }, t('edit')),
            el(
              'button',
              {
                class: 'btn sm danger',
                type: 'button',
                onClick: async () => {
                  await api(`/api/channels/${ch.id}`, { method: 'DELETE' });
                  toast(t('deleted'));
                  await reloadData();
                  render();
                },
              },
              t('del')
            )
          )
        )
      );
    });

    return el(
      'div',
      null,
      el(
        'div',
        { class: 'topbar' },
        el('h1', null, t('channels')),
        el('button', { class: 'btn primary', type: 'button', onClick: () => openChannelModal(null) }, '+ ' + t('addChannel'))
      ),
      el(
        'div',
        { class: 'card' },
        rows.length
          ? el(
              'div',
              { class: 'table-wrap' },
              el(
                'table',
                null,
                el('thead', null, el('tr', null, el('th', null, t('name')), el('th', null, t('kind')), el('th', null, 'Status'), el('th', null, ''))),
                el('tbody', null, rows)
              )
            )
          : el('div', { class: 'empty' }, t('noChannels'))
      )
    );
  }

  function openChannelModal(existing) {
    let chosenKind = existing ? existing.kind : 'jotby';
    const nameIn = el('input', { type: 'text', value: existing ? existing.name : '' });
    const enabledIn = el('input', { type: 'checkbox', checked: existing ? existing.enabled : true });
    const dynamicFields = el('div');
    const kindGrid = el('div', { class: 'kind-grid' });
    let fieldInputs = {};

    const renderDynamic = () => {
      dynamicFields.replaceChildren();
      fieldInputs = {};
      const spec = CHANNEL_TYPES.find((c) => c.kind === chosenKind) || CHANNEL_TYPES[0];
      if (!existing && !nameIn.value.trim()) {
        nameIn.placeholder = state.lang === 'zh' ? spec.zh : spec.en;
      }
      for (const f of spec.fields) {
        const curVal = existing && existing.config && existing.config[f.key] !== undefined ? String(existing.config[f.key]) : '';
        const inp = el('input', {
          type: f.secret && curVal === '***' ? 'password' : 'text',
          value: curVal,
          placeholder: f.placeholder || '',
          autocomplete: 'off',
        });
        fieldInputs[f.key] = inp;
        dynamicFields.appendChild(
          el('div', { class: 'field' }, el('label', null, state.lang === 'zh' ? f.zh : f.en), inp)
        );
      }
    };

    const renderKinds = () => {
      kindGrid.replaceChildren();
      for (const c of CHANNEL_TYPES) {
        kindGrid.appendChild(
          el(
            'button',
            {
              type: 'button',
              class: 'kind-btn' + (c.kind === chosenKind ? ' active' : ''),
              onClick: () => {
                chosenKind = c.kind;
                renderKinds();
                renderDynamic();
              },
            },
            state.lang === 'zh' ? c.zh : c.en
          )
        );
      }
    };

    if (!existing) renderKinds();
    renderDynamic();

    const saveBtn = el(
      'button',
      {
        class: 'btn primary',
        type: 'button',
        onClick: async () => {
          const cfg = {};
          for (const [k, inp] of Object.entries(fieldInputs)) {
            if (inp.value.trim() !== '') cfg[k] = inp.value.trim();
          }
          const chName = nameIn.value.trim() || nameIn.placeholder || chosenKind;
          saveBtn.disabled = true;
          try {
            if (existing) {
              await api(`/api/channels/${existing.id}`, {
                method: 'PUT',
                body: { name: chName, kind: chosenKind, config: cfg, enabled: enabledIn.checked },
              });
            } else {
              const created = await api('/api/channels', {
                method: 'POST',
                body: { name: chName, kind: chosenKind, config: cfg, enabled: enabledIn.checked },
              });
              if (chosenKind === 'clawbot' && created.channel) {
                await reloadData();
                render();
                openClawbotQrModal(created.channel);
                return;
              }
            }
            toast(t('saved'));
            closeModal();
            await reloadData();
            render();
          } catch (err) {
            toast(err.message, 'bad');
          } finally {
            saveBtn.disabled = false;
          }
        },
      },
      t('save')
    );

    const body = el(
      'div',
      null,
      !existing ? kindGrid : null,
      el('div', { class: 'field' }, el('label', null, t('name')), nameIn),
      dynamicFields,
      el('label', { class: 'check-row' }, enabledIn, t('enabled'))
    );

    openModal(existing ? t('editChannel') : t('addChannel'), body, [
      el('button', { class: 'btn', type: 'button', onClick: closeModal }, t('cancel')),
      saveBtn,
    ]);
  }

  function renderSafeSvg(svgString) {
    const wrap = el('div', { class: 'qr-box' });
    if (!svgString) return wrap;
    const doc = new DOMParser().parseFromString(svgString, 'image/svg+xml');
    const svg = doc.documentElement;
    if (!svg || svg.nodeName.toLowerCase() !== 'svg') return wrap;
    const allowed = new Set(['svg', 'rect', 'path', 'g']);
    const clean = (node) => {
      for (const child of [...node.children]) {
        if (!allowed.has(child.tagName.toLowerCase())) child.remove();
        else clean(child);
      }
      for (const attr of [...node.attributes]) {
        if (attr.name.toLowerCase().startsWith('on')) node.removeAttribute(attr.name);
      }
    };
    clean(svg);
    wrap.appendChild(document.importNode(svg, true));
    return wrap;
  }

  function openClawbotQrModal(ch) {
    const box = el('div', { style: 'text-align:center;' }, el('div', { class: 'empty' }, '...'));
    openModal(`${ch.name} · ${t('qrBind')}`, box, [
      el('button', { class: 'btn', type: 'button', onClick: closeModal }, t('close')),
    ]);

    const updateView = (sess) => {
      box.replaceChildren();
      if (sess.status === 'connected') {
        box.appendChild(el('div', { class: 'pill good', style: 'margin:14px 0;font-size:14px;' }, t('qrConnected')));
        if (sess.users && sess.users.length) {
          for (const u of sess.users) {
            const hrs = Math.floor(u.expiresInSecs / 3600);
            box.appendChild(
              el(
                'div',
                { class: 'code-box' },
                `${u.nickname || u.userId} — ${u.tokenActive ? `${hrs}h active` : 'expired (>24h)'}`
              )
            );
          }
        } else {
          box.appendChild(el('p', { class: 'muted' }, t('qrScanPrompt')));
        }
        box.appendChild(
          el(
            'button',
            {
              class: 'btn danger sm',
              type: 'button',
              onClick: async () => {
                const r = await api(`/api/clawbot/${ch.id}/logout`, { method: 'POST' });
                updateView(r.session);
                await reloadData();
                render();
              },
            },
            t('qrDisconnect')
          )
        );
        return;
      }
      if (sess.qrSvg) {
        box.appendChild(renderSafeSvg(sess.qrSvg));
      }
      box.appendChild(el('p', { class: 'muted' }, t('qrScanPrompt')));
      if (sess.error) {
        box.appendChild(el('div', { class: 'muted', style: 'color:var(--bad);margin-top:6px;' }, sess.error));
      }
      box.appendChild(
        el(
          'button',
          { class: 'btn sm', type: 'button', style: 'margin-top:10px;', onClick: startQr },
          t('qrRefresh')
        )
      );
    };

    const startQr = async () => {
      try {
        const r = await api(`/api/clawbot/${ch.id}/login/start`, { method: 'POST' });
        updateView(r.session);
      } catch (err) {
        box.replaceChildren(el('div', { class: 'empty', style: 'color:var(--bad);' }, err.message));
      }
    };

    api(`/api/clawbot/${ch.id}/login/status`)
      .then((r) => {
        if (r.session && r.session.status === 'connected') updateView(r.session);
        else startQr();
      })
      .catch(startQr);

    state.clawbotTimer = setInterval(async () => {
      try {
        const r = await api(`/api/clawbot/${ch.id}/login/status`);
        if (r.session) {
          updateView(r.session);
          if (r.session.status === 'connected') {
            await reloadData();
          }
        }
      } catch {
        // ignore transient polling failure
      }
    }, 2500);
  }

  function renderSourcesTab() {
    const rows = state.sources.map((sr) => {
      const hookUrl = `${baseOrigin()}/hook/${sr.token}`;
      const routeNames =
        sr.channelIds.length === 0
          ? t('allEnabled')
          : sr.channelIds
              .map((id) => {
                const hit = state.channels.find((c) => c.channel.id === id);
                return hit ? hit.channel.name : null;
              })
              .filter(Boolean)
              .join(', ');

      return el(
        'tr',
        null,
        el('td', null, el('strong', null, sr.name)),
        el('td', null, el('span', { class: 'pill plain' }, presetLabel(sr.preset))),
        el('td', { class: 'muted' }, routeNames || t('allEnabled')),
        el('td', { class: 'mono muted' }, String(sr.totalReceived || 0)),
        el(
          'td',
          { class: 'right' },
          el(
            'div',
            { class: 'actions', style: 'justify-content:flex-end;' },
            el('button', { class: 'btn sm primary', type: 'button', onClick: () => openSourceGuideModal(sr, hookUrl) }, t('guide')),
            el('button', { class: 'btn sm', type: 'button', onClick: () => copyText(hookUrl) }, t('copy') + ' URL'),
            el(
              'button',
              {
                class: 'btn sm',
                type: 'button',
                onClick: async (e) => {
                  e.currentTarget.disabled = true;
                  try {
                    const r = await api(`/api/sources/${sr.id}/test`, { method: 'POST' });
                    toast(`${t('sentOk')}: ${r.report.succeeded}/${r.report.matchedChannels}`);
                    await reloadData();
                    render();
                  } catch (err) {
                    toast(err.message, 'bad');
                  } finally {
                    e.currentTarget.disabled = false;
                  }
                },
              },
              t('simulate')
            ),
            el('button', { class: 'btn sm', type: 'button', onClick: () => openSourceModal(sr) }, t('edit')),
            el(
              'button',
              {
                class: 'btn sm danger',
                type: 'button',
                onClick: async () => {
                  await api(`/api/sources/${sr.id}`, { method: 'DELETE' });
                  toast(t('deleted'));
                  await reloadData();
                  render();
                },
              },
              t('del')
            )
          )
        )
      );
    });

    return el(
      'div',
      null,
      el(
        'div',
        { class: 'topbar' },
        el('h1', null, t('sources')),
        el('button', { class: 'btn primary', type: 'button', onClick: () => openSourceModal(null) }, '+ ' + t('addSource'))
      ),
      el(
        'div',
        { class: 'card' },
        rows.length
          ? el(
              'div',
              { class: 'table-wrap' },
              el(
                'table',
                null,
                el(
                  'thead',
                  null,
                  el('tr', null, el('th', null, t('name')), el('th', null, t('preset')), el('th', null, t('routeTo')), el('th', null, 'Count'), el('th', null, ''))
                ),
                el('tbody', null, rows)
              )
            )
          : el('div', { class: 'empty' }, t('noSources'))
      )
    );
  }

  function openSourceModal(existing) {
    const presetSel = el(
      'select',
      null,
      SOURCE_PRESETS.map((p) =>
        el(
          'option',
          { value: p.value, selected: existing ? existing.preset === p.value : p.value === 'moviepilot' },
          state.lang === 'zh' ? p.zh : p.en
        )
      )
    );
    const nameIn = el('input', {
      type: 'text',
      value: existing ? existing.name : 'MoviePilot 刷流通知',
    });
    presetSel.addEventListener('change', () => {
      if (!existing) {
        const hit = SOURCE_PRESETS.find((p) => p.value === presetSel.value);
        if (hit) nameIn.value = hit.en;
      }
    });

    const chosenChannels = new Set(existing ? existing.channelIds : []);
    const chPills = el('div', { class: 'check-pills' });
    const renderChPills = () => {
      chPills.replaceChildren();
      chPills.appendChild(
        el(
          'button',
          {
            type: 'button',
            class: 'check-pill' + (chosenChannels.size === 0 ? ' on' : ''),
            onClick: () => {
              chosenChannels.clear();
              renderChPills();
            },
          },
          t('allEnabled')
        )
      );
      for (const item of state.channels) {
        const ch = item.channel;
        const on = chosenChannels.has(ch.id);
        chPills.appendChild(
          el(
            'button',
            {
              type: 'button',
              class: 'check-pill' + (on ? ' on' : ''),
              onClick: () => {
                if (on) chosenChannels.delete(ch.id);
                else chosenChannels.add(ch.id);
                renderChPills();
              },
            },
            ch.name
          )
        );
      }
    };
    renderChPills();

    const prefixIn = el('input', { type: 'text', value: existing ? existing.titlePrefix : '' });
    const filterIn = el('input', { type: 'text', value: existing ? existing.keywordFilter : '' });
    const hmacIn = el('input', { type: 'password', value: (existing && existing.hmacSecret) || '', autocomplete: 'off' });
    const rateIn = el('input', { type: 'number', value: existing ? existing.rateLimitPerMin : 60, min: 1, max: 10000 });
    const enabledIn = el('input', { type: 'checkbox', checked: existing ? existing.enabled : true });

    const saveBtn = el(
      'button',
      {
        class: 'btn primary',
        type: 'button',
        onClick: async () => {
          saveBtn.disabled = true;
          try {
            const payload = {
              name: nameIn.value.trim() || 'Webhook',
              preset: presetSel.value,
              channelIds: [...chosenChannels],
              titlePrefix: prefixIn.value,
              keywordFilter: filterIn.value,
              hmacSecret: hmacIn.value.trim() || null,
              rateLimitPerMin: Number(rateIn.value) || 60,
              enabled: enabledIn.checked,
            };
            if (existing) {
              await api(`/api/sources/${existing.id}`, { method: 'PUT', body: payload });
              toast(t('saved'));
              closeModal();
              await reloadData();
              render();
            } else {
              const r = await api('/api/sources', { method: 'POST', body: payload });
              await reloadData();
              render();
              openSourceGuideModal(r.source, `${baseOrigin()}/hook/${r.source.token}`);
            }
          } catch (err) {
            toast(err.message, 'bad');
          } finally {
            saveBtn.disabled = false;
          }
        },
      },
      t('save')
    );

    const body = el(
      'div',
      null,
      el('div', { class: 'field' }, el('label', null, t('preset')), presetSel),
      el('div', { class: 'field' }, el('label', null, t('name')), nameIn),
      el('div', { class: 'field' }, el('label', null, t('routeTo')), chPills),
      el(
        'div',
        { class: 'row-fields' },
        el('div', { class: 'field' }, el('label', null, t('titlePrefix')), prefixIn),
        el('div', { class: 'field' }, el('label', null, t('rateLimit')), rateIn)
      ),
      el(
        'div',
        { class: 'row-fields' },
        el('div', { class: 'field' }, el('label', null, t('keywordFilter')), filterIn),
        el('div', { class: 'field' }, el('label', null, t('hmacSecret')), hmacIn)
      ),
      el('label', { class: 'check-row' }, enabledIn, t('enabled'))
    );

    openModal(existing ? t('editSource') : t('addSource'), body, [
      el('button', { class: 'btn', type: 'button', onClick: closeModal }, t('cancel')),
      saveBtn,
    ]);
  }

  function openSourceGuideModal(sr, hookUrl) {
    const presetSpec = SOURCE_PRESETS.find((p) => p.value === sr.preset) || SOURCE_PRESETS[SOURCE_PRESETS.length - 1];
    const urlIn = el('input', { type: 'text', value: hookUrl, readonly: true });
    const curlCmd = `curl -X POST '${hookUrl}' -H 'Content-Type: application/json' -d '{"title":"刷流日报","text":"今日上传 240 GB"}'`;

    const body = el(
      'div',
      null,
      el('label', { class: 'stat-label' }, 'POST ' + t('webhookUrl')),
      el(
        'div',
        { class: 'copy-line', style: 'margin-top:6px;' },
        urlIn,
        el('button', { class: 'btn primary sm', type: 'button', onClick: () => copyText(hookUrl) }, t('copy'))
      ),
      el(
        'div',
        { style: 'display:flex;justify-content:space-between;align-items:center;' },
        el('label', { class: 'stat-label' }, t('bodyTemplate')),
        presetSpec.template.startsWith('{')
          ? el('button', { class: 'btn sm', type: 'button', onClick: () => copyText(presetSpec.template) }, t('copy'))
          : null
      ),
      el('pre', { class: 'code-box' }, presetSpec.template),
      el('label', { class: 'stat-label' }, 'cURL'),
      el('pre', { class: 'code-box' }, curlCmd)
    );

    openModal(`${sr.name} · ${t('guide')}`, body, [
      el(
        'button',
        {
          class: 'btn danger sm',
          type: 'button',
          onClick: async () => {
            const r = await api(`/api/sources/${sr.id}/rotate`, { method: 'POST' });
            await reloadData();
            render();
            openSourceGuideModal(r.source, `${baseOrigin()}/hook/${r.source.token}`);
          },
        },
        t('rotate')
      ),
      el(
        'button',
        {
          class: 'btn',
          type: 'button',
          onClick: async () => {
            try {
              const r = await api(`/api/sources/${sr.id}/test`, { method: 'POST' });
              toast(`${t('sentOk')}: ${r.report.succeeded}/${r.report.matchedChannels}`);
              await reloadData();
              render();
            } catch (err) {
              toast(err.message, 'bad');
            }
          },
        },
        t('simulate')
      ),
      el('button', { class: 'btn primary', type: 'button', onClick: closeModal }, t('close')),
    ]);
  }

  function renderDeliveriesTab() {
    return el(
      'div',
      null,
      el(
        'div',
        { class: 'topbar' },
        el('h1', null, t('deliveries')),
        el(
          'button',
          {
            class: 'btn',
            type: 'button',
            onClick: async () => {
              await reloadData();
              render();
            },
          },
          '↻'
        )
      ),
      el('div', { class: 'card' }, renderDeliveryTable(state.deliveries))
    );
  }

  function renderDeliveryTable(items) {
    if (!items || !items.length) return el('div', { class: 'empty' }, t('noDeliveries'));
    const rows = items.map((d) =>
      el(
        'tr',
        null,
        el('td', { class: 'mono muted' }, formatTime(d.createdAt)),
        el('td', null, el('strong', null, d.eventTitle), d.errorText ? el('div', { class: 'muted', style: 'color:var(--bad);' }, d.errorText) : null),
        el('td', { class: 'muted' }, d.sourceName),
        el('td', null, d.channelName),
        el(
          'td',
          null,
          el('span', { class: 'pill ' + (d.status === 'ok' ? 'good' : 'bad') }, d.status === 'ok' ? `${d.latencyMs} ms` : t('statusFailed'))
        ),
        el(
          'td',
          { class: 'right' },
          el(
            'button',
            {
              class: 'btn sm',
              type: 'button',
              onClick: async (e) => {
                e.currentTarget.disabled = true;
                try {
                  const r = await api(`/api/deliveries/${d.id}/retry`, { method: 'POST' });
                  if (r.delivery.outcome.ok) toast(t('sentOk'));
                  else toast(r.delivery.outcome.error || 'Failed', 'bad');
                  await reloadData();
                  render();
                } catch (err) {
                  toast(err.message, 'bad');
                } finally {
                  e.currentTarget.disabled = false;
                }
              },
            },
            t('retry')
          )
        )
      )
    );
    return el(
      'div',
      { class: 'table-wrap' },
      el(
        'table',
        null,
        el('thead', null, el('tr', null, el('th', null, 'Time'), el('th', null, t('title')), el('th', null, 'Source'), el('th', null, 'Channel'), el('th', null, 'Status'), el('th', null, ''))),
        el('tbody', null, rows)
      )
    );
  }

  function renderSettingsTab() {
    const curIn = el('input', { type: 'password', autocomplete: 'current-password' });
    const nextIn = el('input', { type: 'password', autocomplete: 'new-password' });
    const btn = el('button', { class: 'btn primary', type: 'submit' }, t('updatePw'));

    const pwCard = el(
      'form',
      {
        class: 'card',
        style: 'max-width:480px;',
        onSubmit: async (e) => {
          e.preventDefault();
          btn.disabled = true;
          try {
            await api('/api/auth/password', {
              method: 'POST',
              body: { currentPassword: curIn.value, newPassword: nextIn.value },
            });
            curIn.value = '';
            nextIn.value = '';
            toast(t('saved'));
          } catch (err) {
            toast(err.message, 'bad');
          } finally {
            btn.disabled = false;
          }
        },
      },
      el('div', { class: 'card-head' }, el('h2', null, t('changePw'))),
      el('div', { class: 'field' }, el('label', null, t('currentPassword')), curIn),
      el('div', { class: 'field' }, el('label', null, t('newPassword')), nextIn),
      btn
    );

    return el('div', null, el('div', { class: 'topbar' }, el('h1', null, t('settings'))), pwCard);
  }

  refreshAuth().catch((err) => {
    $app.replaceChildren(el('div', { class: 'empty', style: 'color:var(--bad);padding:60px;' }, err.message));
  });
})();
