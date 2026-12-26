(() => {
  'use strict';

  const $app = document.getElementById('app');
  const $dialog = document.getElementById('dialog');
  const $toasts = document.getElementById('toasts');
  const SVG_NS = 'http://www.w3.org/2000/svg';

  const TOKEN_KEY = 'palveni.push.token';
  const LANG_KEY = 'palveni.push.lang';
  const THEME_KEY = 'palveni.push.theme';
  const BASE = location.pathname.replace(/[^/]*$/, '');

  const state = {
    lang: localStorage.getItem(LANG_KEY) || (navigator.language.startsWith('zh') ? 'zh' : 'en'),
    // Dark studio palette by default; supports 'dark', 'light', or 'auto'
    theme: localStorage.getItem(THEME_KEY) || 'dark',
    tab: 'overview',
    auth: null,
    overview: null,
    channels: [],
    sources: [],
    deliveries: [],
    selectedDeliveryId: null,
    deliveryStatusFilter: 'all',
    deliveryChannelFilter: 'all',
    deliveryQuery: '',
    clawbotTimer: null,
  };

  function resolveEffectiveTheme(pref) {
    if (pref === 'light') return 'light';
    if (pref === 'dark') return 'dark';
    return matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
  }

  function applyTheme(pref) {
    state.theme = pref;
    localStorage.setItem(THEME_KEY, pref);
    document.documentElement.dataset.theme = resolveEffectiveTheme(pref);
  }
  applyTheme(state.theme);
  matchMedia('(prefers-color-scheme: light)').addEventListener('change', () => {
    if (state.theme === 'auto') {
      document.documentElement.dataset.theme = resolveEffectiveTheme('auto');
    }
  });

  if ($dialog && !('closedBy' in HTMLDialogElement.prototype)) {
    const outside = (e) => {
      const r = $dialog.getBoundingClientRect();
      return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    };
    let pressedOutside = false;
    $dialog.addEventListener('pointerdown', (e) => {
      pressedOutside = outside(e);
    });
    $dialog.addEventListener('pointerup', (e) => {
      if (pressedOutside && outside(e)) $dialog.close();
    });
  }
  if ($dialog) {
    $dialog.addEventListener('close', () => {
      if (state.clawbotTimer) {
        clearInterval(state.clawbotTimer);
        state.clawbotTimer = null;
      }
      $dialog.returnValue = '';
    });
  }

  const ICONS = {
    overview: [
      ['rect', { x: 3, y: 3, width: 7.5, height: 8.5, rx: 2 }],
      ['rect', { x: 13.5, y: 3, width: 7.5, height: 5.5, rx: 2 }],
      ['rect', { x: 13.5, y: 11.5, width: 7.5, height: 9.5, rx: 2 }],
      ['rect', { x: 3, y: 14.5, width: 7.5, height: 6.5, rx: 2 }],
    ],
    channels: [
      ['path', { d: 'M21 3L3 10.5l7.4 2.8L13.2 21 21 3z' }],
      ['path', { d: 'M10.4 13.3L21 3' }],
    ],
    sources: [
      ['path', { d: 'M4 7h6l3 5-3 5H4' }],
      ['path', { d: 'M13 12h7m0 0l-3-3m3 3l-3 3' }],
    ],
    deliveries: [['path', { d: 'M3 12h4l2.8-6.5 4.4 13L17 12h4' }]],
    settings: [
      ['path', { d: 'M4 7h9M17.5 7H20M4 17h3M11.5 17H20' }],
      ['circle', { cx: 15.2, cy: 7, r: 2.3 }],
      ['circle', { cx: 9.2, cy: 17, r: 2.3 }],
    ],
    shield: [
      ['path', { d: 'M12 3l7 3v5c0 4.6-3 8.3-7 10-4-1.7-7-5.4-7-10V6z' }],
      ['path', { d: 'M9 12l2 2 4-4' }],
    ],
    chat: [
      ['path', { d: 'M20 11.5a7.5 7.5 0 0 1-11.2 6.5L4 19l1.2-4.3A7.5 7.5 0 1 1 20 11.5z' }],
      ['path', { d: 'M9 11.5h.01M12 11.5h.01M15 11.5h.01' }],
    ],
    bolt: [['path', { d: 'M13 2L4.5 13.5H12L11 22l8.5-11.5H12z' }]],
    bell: [
      ['path', { d: 'M6 9a6 6 0 0 1 12 0c0 5 2 6.5 2 6.5H4S6 14 6 9' }],
      ['path', { d: 'M10 19a2 2 0 0 0 4 0' }],
    ],
    code: [['path', { d: 'M8 8l-4 4 4 4M16 8l4 4-4 4M13.5 5l-3 14' }]],
    globe: [
      ['circle', { cx: 12, cy: 12, r: 9 }],
      ['path', { d: 'M3.5 9h17M3.5 15h17M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18' }],
    ],
    qr: [
      ['rect', { x: 3.5, y: 3.5, width: 6.5, height: 6.5, rx: 1.2 }],
      ['rect', { x: 14, y: 3.5, width: 6.5, height: 6.5, rx: 1.2 }],
      ['rect', { x: 3.5, y: 14, width: 6.5, height: 6.5, rx: 1.2 }],
      ['path', { d: 'M14 14h3v3h-3zM18.5 14v2.5M14 19.5h6.5M19 17.5v2' }],
    ],
    plus: [['path', { d: 'M12 5v14M5 12h14' }]],
    copy: [
      ['rect', { x: 9, y: 9, width: 11, height: 11, rx: 2.2 }],
      ['path', { d: 'M5 15V6a2 2 0 0 1 2-2h9' }],
    ],
    check: [['path', { d: 'M5 12.5l4.2 4.2L19 7' }]],
    refresh: [
      ['path', { d: 'M20 11a8 8 0 1 0 2 5.3' }],
      ['path', { d: 'M20 4v7h-7' }],
    ],
    trash: [['path', { d: 'M4 7h16M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13' }]],
    edit: [['path', { d: 'M16.5 3.5a2.1 2.1 0 0 1 3 3L8 18l-4 1 1-4z' }]],
    play: [['path', { d: 'M7 5.5l11 6.5-11 6.5z' }]],
    sun: [
      ['circle', { cx: 12, cy: 12, r: 4 }],
      ['path', { d: 'M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4' }],
    ],
    moon: [['path', { d: 'M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z' }]],
    logout: [
      ['path', { d: 'M14 4h4a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-4' }],
      ['path', { d: 'M10 16l-4-4 4-4M6 12h10' }],
    ],
    close: [['path', { d: 'M6 6l12 12M18 6L6 18' }]],
    lock: [
      ['rect', { x: 5, y: 10.5, width: 14, height: 10, rx: 2.2 }],
      ['path', { d: 'M8 10.5V8a4 4 0 0 1 8 0v2.5' }],
    ],
  };

  function icon(name, size = 16) {
    const svg = document.createElementNS(SVG_NS, 'svg');
    svg.setAttribute('width', String(size));
    svg.setAttribute('height', String(size));
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '1.85');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    svg.setAttribute('aria-hidden', 'true');
    for (const [tag, attrs] of ICONS[name] || ICONS.bolt) {
      const node = document.createElementNS(SVG_NS, tag);
      for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
      svg.appendChild(node);
    }
    return svg;
  }

  const I18N = {
    zh: {
      overview: '概览',
      channels: '推送渠道',
      sources: '接入来源',
      deliveries: '投递记录',
      settings: '设置',
      setupTitle: '初始化管理员密码',
      loginTitle: '管理员登录',
      setupCode: '一次性初始化码（见启动日志或 palp setup-code）',
      password: '管理员密码',
      newPassword: '新密码（至少 8 位）',
      currentPassword: '当前密码',
      remember: '在此浏览器保持登录 7 天',
      setupBtn: '设置密码并进入',
      loginBtn: '登录',
      logout: '退出',
      lanOnly: '局域网保护',
      wanOpen: '公网管理已开',
      activeChannels: '活跃渠道',
      activeSources: '接入来源',
      vol24h: '24 小时投递',
      successRate: '投递成功率',
      routingMatrix: '消息路由拓扑',
      inbound: '入站来源',
      outbound: '分发渠道',
      quickSend: '快捷投递',
      latestPulses: '最近动态',
      inspector: '投递详情',
      title: '标题',
      body: '内容',
      linkOpt: '跳转链接（可选）',
      sendNow: '立即发送',
      allEnabled: '全部启用渠道',
      recentDeliveries: '实时投递流',
      viewAll: '全部记录',
      addChannel: '添加渠道',
      catDirect: '即时通讯与个人终端',
      catTeam: '团队协作群机器人与应用',
      catDev: '自建网关与自定义协议',
      editChannel: '编辑渠道',
      addSource: '添加来源',
      catMedia: '影音刷流与定时任务',
      catOps: '运维监控与代码仓库',
      editSource: '编辑来源',
      name: '名称',
      kind: '渠道类型',
      preset: '来源模板',
      routeTo: '分发渠道',
      titlePrefix: '标题前缀（可选）',
      keywordFilter: '关键词过滤（可选）',
      hmacSecret: 'HMAC 密钥（可选）',
      rateLimit: '每分钟限流',
      enabled: '启用',
      save: '保存',
      cancel: '取消',
      close: '关闭',
      confirmDelTitle: '确认删除「{name}」？',
      confirmDelBtn: '确认删除',
      test: '测试',
      simulate: '模拟推送',
      guide: '接入配置',
      edit: '编辑',
      del: '删除',
      retry: '重试',
      copy: '复制',
      copied: '已复制',
      rotate: '轮换令牌',
      qrBind: '扫码绑定',
      qrScanPrompt: '使用微信扫一扫绑定，随后在微信向机器人发任意消息即可激活 24h 推送窗口',
      qrConnected: '微信龙虾已连接',
      qrRefresh: '刷新二维码',
      qrDisconnect: '断开绑定',
      statusOk: '正常',
      statusFailed: '失败',
      statusIdle: '待命',
      statusPaused: '已停用',
      filterAll: '全部',
      searchPlaceholder: '搜索标题、来源或错误…',
      noDeliveries: '暂无投递记录',
      sentOk: '已分发',
      saved: '已保存',
      deleted: '已删除',
      webhookUrl: 'Webhook 地址',
      bodyTemplate: 'JSON 模板',
      receivedCount: '累计 {n} 条',
      gatewayInfo: '网关状态',
      version: '版本',
      adminScope: '管理边界',
      webhookOrigin: 'Webhook 基准地址',
      cliPush: '命令行无状态直推',
      preferences: '界面偏好',
      theme: '主题外观',
      themeAuto: '系统',
      themeDark: '深色',
      themeLight: '浅色',
      language: '界面语言',
      changePw: '修改管理员密码',
      updatePw: '更新密码',
      colTime: '时间',
      colEvent: '消息内容',
      colFlow: '路由',
      colStatus: '耗时 / 状态',
      reqResp: '请求与响应',
    },
    en: {
      overview: 'Overview',
      channels: 'Channels',
      sources: 'Sources',
      deliveries: 'Deliveries',
      settings: 'Settings',
      setupTitle: 'Initialize Admin Password',
      loginTitle: 'Administrator Sign In',
      setupCode: 'One-time setup code (from startup log or palp setup-code)',
      password: 'Password',
      newPassword: 'New password (8+ characters)',
      currentPassword: 'Current password',
      remember: 'Keep me signed in for 7 days',
      setupBtn: 'Set Password & Enter',
      loginBtn: 'Sign In',
      logout: 'Sign Out',
      lanOnly: 'LAN Protected',
      wanOpen: 'WAN Admin Open',
      activeChannels: 'Active Channels',
      activeSources: 'Active Sources',
      vol24h: '24h Volume',
      successRate: 'Success Rate',
      routingMatrix: 'Signal Routing Matrix',
      inbound: 'Inbound Sources',
      outbound: 'Outbound Channels',
      quickSend: 'Quick Dispatch',
      latestPulses: 'Latest Pulses',
      inspector: 'Delivery Inspector',
      title: 'Title',
      body: 'Message',
      linkOpt: 'Link URL (optional)',
      sendNow: 'Send Now',
      allEnabled: 'All enabled channels',
      recentDeliveries: 'Live Delivery Stream',
      viewAll: 'View All',
      addChannel: 'Add Channel',
      catDirect: 'Direct Messaging & Mobile Push',
      catTeam: 'Team Collaboration Bots & Apps',
      catDev: 'Self-Hosted Gateways & Webhooks',
      editChannel: 'Edit Channel',
      addSource: 'Add Source',
      catMedia: 'Media Automation & Cron Panels',
      catOps: 'Monitoring, Git & Generic Hooks',
      editSource: 'Edit Source',
      name: 'Name',
      kind: 'Platform',
      preset: 'Preset',
      routeTo: 'Target Channels',
      titlePrefix: 'Title Prefix (optional)',
      keywordFilter: 'Keyword Filter (optional)',
      hmacSecret: 'HMAC Secret (optional)',
      rateLimit: 'Max / min',
      enabled: 'Enabled',
      save: 'Save',
      cancel: 'Cancel',
      close: 'Close',
      confirmDelTitle: 'Delete "{name}"?',
      confirmDelBtn: 'Delete',
      test: 'Test',
      simulate: 'Simulate',
      guide: 'Endpoint & Guide',
      edit: 'Edit',
      del: 'Delete',
      retry: 'Retry',
      copy: 'Copy',
      copied: 'Copied',
      rotate: 'Rotate Token',
      qrBind: 'Scan QR',
      qrScanPrompt: 'Scan with WeChat, then send any message to the bot in WeChat to activate push',
      qrConnected: 'WeChat ClawBot Connected',
      qrRefresh: 'Refresh QR',
      qrDisconnect: 'Disconnect',
      statusOk: 'Healthy',
      statusFailed: 'Failed',
      statusIdle: 'Idle',
      statusPaused: 'Paused',
      filterAll: 'All',
      searchPlaceholder: 'Filter title, source, error…',
      noDeliveries: 'No deliveries recorded yet.',
      sentOk: 'Dispatched',
      saved: 'Saved',
      deleted: 'Deleted',
      webhookUrl: 'Webhook URL',
      bodyTemplate: 'JSON Payload',
      receivedCount: '{n} received',
      gatewayInfo: 'Gateway Runtime',
      version: 'Version',
      adminScope: 'Admin Perimeter',
      webhookOrigin: 'Webhook Origin',
      cliPush: 'Stateless CLI Push',
      preferences: 'Appearance & Locale',
      theme: 'Theme',
      themeAuto: 'Auto',
      themeDark: 'Dark',
      themeLight: 'Light',
      language: 'Language',
      changePw: 'Administrator Password',
      updatePw: 'Update Password',
      colTime: 'Time',
      colEvent: 'Event',
      colFlow: 'Route',
      colStatus: 'Status',
      reqResp: 'Transport Summary',
    },
  };

  const CHANNEL_TYPES = [
    {
      kind: 'jotby',
      group: 'catDirect',
      icon: 'shield',
      tone: 'coral',
      tag: 'E2EE · P-256',
      zh: 'JotBy 加密推送',
      en: 'JotBy E2EE Push',
      fields: [
        { key: 'address', zh: 'JotBy 完整接收地址（含 # 公钥）', en: 'Full JotBy Address (including #key)', placeholder: 'https://push.palveni.com/p/...#...', secret: true },
        { key: 'source', zh: '默认来源名（可选）', en: 'Source Label (optional)', placeholder: 'MoviePilot' },
      ],
    },
    {
      kind: 'clawbot',
      group: 'catDirect',
      icon: 'chat',
      tone: 'green',
      tag: 'iLink QR',
      zh: '微信龙虾 (扫码直连)',
      en: 'WeChat ClawBot (QR)',
      fields: [
        { key: 'targetUserId', zh: '指定接收微信 ID（可选，留空发给最近活跃用户）', en: 'Target WeChat User ID (optional)', placeholder: '' },
      ],
    },
    {
      kind: 'bark',
      group: 'catDirect',
      icon: 'bell',
      tone: 'coral',
      tag: 'APNs Push',
      zh: 'Bark (iOS)',
      en: 'Bark (iOS)',
      fields: [
        { key: 'deviceKey', zh: '设备 Key', en: 'Device Key', placeholder: '', secret: true },
        { key: 'serverUrl', zh: '服务器地址（默认官方）', en: 'Server URL', placeholder: 'https://api.day.app' },
      ],
    },
    {
      kind: 'telegram',
      group: 'catDirect',
      icon: 'channels',
      tone: 'sky',
      tag: 'Bot API',
      zh: 'Telegram Bot',
      en: 'Telegram Bot',
      fields: [
        { key: 'botToken', zh: 'Bot Token', en: 'Bot Token', placeholder: '123456:ABC-DEF...', secret: true },
        { key: 'chatId', zh: 'Chat ID', en: 'Chat ID', placeholder: '-1001234567890' },
        { key: 'baseUrl', zh: '自定义反代地址（可选）', en: 'Custom API Proxy (optional)', placeholder: 'https://api.telegram.org' },
      ],
    },
    {
      kind: 'serverchan',
      group: 'catDirect',
      icon: 'chat',
      tone: 'teal',
      tag: 'Turbo · v³',
      zh: 'Server酱',
      en: 'ServerChan',
      fields: [
        { key: 'sendKey', zh: 'SendKey（兼容 Turbo 与 Server酱³）', en: 'SendKey', placeholder: 'SCT...', secret: true },
      ],
    },
    {
      kind: 'wecom_bot',
      group: 'catTeam',
      icon: 'chat',
      tone: 'blue',
      tag: 'Group Webhook',
      zh: '企业微信群机器人',
      en: 'WeCom Group Bot',
      fields: [
        { key: 'webhookUrl', zh: '机器人 Webhook 地址', en: 'Webhook URL', placeholder: 'https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=...', secret: true },
        { key: 'msgType', zh: '格式 (markdown / text)', en: 'Format (markdown / text)', placeholder: 'markdown' },
      ],
    },
    {
      kind: 'wecom_app',
      group: 'catTeam',
      icon: 'shield',
      tone: 'blue',
      tag: 'Corp Agent',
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
      group: 'catTeam',
      icon: 'bolt',
      tone: 'sky',
      tag: 'HMAC Sign',
      zh: '钉钉群机器人',
      en: 'DingTalk Bot',
      fields: [
        { key: 'webhookUrl', zh: '机器人 Webhook 地址', en: 'Webhook URL', placeholder: 'https://oapi.dingtalk.com/robot/send?access_token=...', secret: true },
        { key: 'signSecret', zh: '加签密钥 SEC...（可选）', en: 'Sign Secret SEC... (optional)', placeholder: 'SEC...', secret: true },
      ],
    },
    {
      kind: 'feishu_bot',
      group: 'catTeam',
      icon: 'channels',
      tone: 'indigo',
      tag: 'Card v2 · HMAC',
      zh: '飞书群机器人',
      en: 'Feishu / Lark Bot',
      fields: [
        { key: 'webhookUrl', zh: '机器人 Webhook 地址', en: 'Webhook URL', placeholder: 'https://open.feishu.cn/open-apis/bot/v2/hook/...', secret: true },
        { key: 'signSecret', zh: '签名校验密钥（可选）', en: 'Sign Secret (optional)', placeholder: '', secret: true },
      ],
    },
    {
      kind: 'openclaw',
      group: 'catDev',
      icon: 'bolt',
      tone: 'amber',
      tag: 'Hooks API',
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
      kind: 'ntfy',
      group: 'catDev',
      icon: 'bell',
      tone: 'orchid',
      tag: 'Topic Pub/Sub',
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
      group: 'catDev',
      icon: 'code',
      tone: 'amber',
      tag: 'HTTP POST · HMAC',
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
    { value: 'moviepilot', group: 'catMedia', icon: 'play', tone: 'coral', tag: 'v3 钉钉直连 · JSON', zh: 'MoviePilot', en: 'MoviePilot', defaultNameZh: 'MoviePilot 刷流通知', template: '// MoviePilot v3：设置 -> 通知 -> 新增通知 -> 钉钉，Webhook 直接填入上方 URL（密钥留空）\n// 自定义 JSON 模式：\n{\n  "title": "{{title}}",\n  "text": "{{text}}",\n  "source": "MoviePilot"\n}' },
    { value: 'nastool', group: 'catMedia', icon: 'play', tone: 'amber', tag: 'POST Webhook', zh: 'NASTool', en: 'NASTool', defaultNameZh: 'NASTool 媒体通知', template: '// NASTool：设置 -> 通知消息 -> 新增 Webhook，请求方式选 POST，URL 填入上方地址（JSON 模板可留空）\n{\n  "title": {{ title }},\n  "text": {{ text }},\n  "url": {{ url }}\n}' },
    { value: 'qinglong', group: 'catMedia', icon: 'code', tone: 'green', tag: 'Cron Script', zh: '青龙面板', en: 'QingLong', defaultNameZh: '青龙定时任务', template: '{\n  "title": "任务通知",\n  "content": "脚本执行完成"\n}' },
    { value: 'qbittorrent', group: 'catMedia', icon: 'sources', tone: 'sky', tag: 'Torrent Hook', zh: 'qBittorrent', en: 'qBittorrent', defaultNameZh: 'qBittorrent 下载完成', template: '{\n  "name": "%N",\n  "category": "%L",\n  "save_path": "%F"\n}' },
    { value: 'uptime_kuma', group: 'catOps', icon: 'deliveries', tone: 'teal', tag: 'Native Payload', zh: 'Uptime Kuma', en: 'Uptime Kuma', defaultNameZh: 'Uptime Kuma 监控', template: 'Uptime Kuma 原生 Webhook 直接填入上方 URL 即可' },
    { value: 'alertmanager', group: 'catOps', icon: 'bell', tone: 'orchid', tag: 'Prometheus · Grafana', zh: 'Alertmanager / Grafana', en: 'Alertmanager', defaultNameZh: 'Alertmanager 告警', template: 'Alertmanager 原生 Webhook 直接填入上方 URL 即可' },
    { value: 'github', group: 'catOps', icon: 'code', tone: 'indigo', tag: 'X-Hub-Signature-256', zh: 'GitHub / Gitea', en: 'GitHub / Gitea', defaultNameZh: 'GitHub Webhook', template: 'Content type 选择 application/json 并填入上方 URL' },
    { value: 'auto', group: 'catOps', icon: 'bolt', tone: 'blue', tag: 'POST JSON · Bark GET', zh: '通用 JSON / GET', en: 'Generic JSON / GET', defaultNameZh: '通用 Webhook', template: '{\n  "title": "通知标题",\n  "body": "通知正文"\n}' },
  ];

  function t(key, vars) {
    let text = (I18N[state.lang] && I18N[state.lang][key]) || I18N.en[key] || key;
    if (vars) {
      for (const [k, v] of Object.entries(vars)) {
        text = text.split('{' + k + '}').join(String(v));
      }
    }
    return text;
  }

  function channelSpec(kind) {
    return CHANNEL_TYPES.find((c) => c.kind === kind) || CHANNEL_TYPES[CHANNEL_TYPES.length - 1];
  }

  function presetSpec(preset) {
    return SOURCE_PRESETS.find((p) => p.value === preset) || SOURCE_PRESETS[SOURCE_PRESETS.length - 1];
  }

  function channelLabel(kind) {
    const s = channelSpec(kind);
    return state.lang === 'zh' ? s.zh : s.en;
  }

  function presetLabel(preset) {
    const s = presetSpec(preset);
    return state.lang === 'zh' ? s.zh : s.en;
  }

  function platBadge(iconName, tone, small = false) {
    return el('div', { class: 'plat-icon' + (small ? ' sm' : ''), 'data-tone': tone }, icon(iconName, small ? 15 : 18));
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
    for (const child of children.flat(Infinity)) {
      if (child === null || child === undefined || child === false) continue;
      node.appendChild(child instanceof Node ? child : document.createTextNode(String(child)));
    }
    return node;
  }

  function toast(msg, kind = 'good') {
    const item = el('div', { class: 'toast ' + kind }, icon(kind === 'good' ? 'check' : 'close', 14), el('span', null, msg));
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
    document.documentElement.lang = state.lang === 'zh' ? 'zh-CN' : 'en';
    render();
  }

  function cycleTheme() {
    const isLight = document.documentElement.dataset.theme === 'light';
    applyTheme(isLight ? 'dark' : 'light');
    render();
  }

  function isLightEffective() {
    return document.documentElement.dataset.theme === 'light';
  }

  function formatTime(ms) {
    if (!ms) return '—';
    return new Date(ms).toLocaleString(state.lang === 'zh' ? 'zh-CN' : 'en-US', {
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
      hour12: false,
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
      api('/api/deliveries?limit=150'),
    ]);
    state.overview = ov;
    state.channels = ch.items || [];
    state.sources = sr.items || [];
    state.deliveries = dl.items || [];
    if (!state.selectedDeliveryId && state.deliveries.length) {
      state.selectedDeliveryId = state.deliveries[0].id;
    }
  }

  function closeModal() {
    if ($dialog && $dialog.open) $dialog.close();
  }

  function openModal(titleText, bodyNode, footerNodes = [], compact = false, focusNode = null) {
    closeModal();
    $dialog.className = 'dialog' + (compact ? ' compact' : '');
    $dialog.replaceChildren(
      el(
        'div',
        { class: 'dialog-head' },
        el('h2', { id: 'dialog-title' }, titleText),
        el(
          'button',
          { class: 'btn sm icon-only ghost', type: 'button', 'aria-label': t('close'), onClick: closeModal },
          icon('close', 15)
        )
      ),
      el('div', { class: 'dialog-body' }, bodyNode),
      footerNodes.length ? el('div', { class: 'dialog-foot' }, footerNodes) : null
    );
    $dialog.showModal();
    if (focusNode && typeof focusNode.focus === 'function') {
      focusNode.focus();
    }
  }

  function confirmDelete(name, onConfirm) {
    const cancelBtn = el('button', { class: 'btn', type: 'button', onClick: closeModal }, t('cancel'));
    const delBtn = el(
      'button',
      {
        class: 'btn danger solid',
        type: 'button',
        onClick: async () => {
          delBtn.disabled = true;
          try {
            await onConfirm();
            closeModal();
          } catch (err) {
            toast(err.message, 'bad');
            delBtn.disabled = false;
          }
        },
      },
      icon('trash', 14),
      t('confirmDelBtn')
    );
    openModal(t('confirmDelTitle', { name }), el('div', { class: 'muted' }, name), [cancelBtn, delBtn], true, cancelBtn);
  }

  function render() {
    $app.replaceChildren();
    if (!state.auth) return;
    if (!state.auth.authenticated) {
      $app.appendChild(renderAuthScreen());
      return;
    }
    $app.appendChild(renderStudio());
  }

  // ---------------------------------------------------------------- Auth Screen

  function renderAuthScreen() {
    const isSetup = !state.auth.initialized;
    const hiddenUser = el('input', {
      type: 'text',
      name: 'username',
      value: 'admin',
      autocomplete: 'username',
      tabindex: '-1',
      'aria-hidden': 'true',
      class: 'sr-only',
      readonly: true,
    });
    const codeInput = el('input', { type: 'text', placeholder: 'XXXX-XXXX-XXXX-XXXX', autocomplete: 'off', autofocus: isSetup });
    const pwInput = el('input', {
      type: 'password',
      placeholder: isSetup ? t('newPassword') : t('password'),
      autocomplete: isSetup ? 'new-password' : 'current-password',
      autofocus: !isSetup,
    });
    const remInput = el('input', { type: 'checkbox' });
    const errBox = el('div', { class: 'form-error' });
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
      hiddenUser,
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
          el('span', { class: 'brand-ver' }, 'v' + (state.auth.version || '0.1.0')),
          el(
            'div',
            { class: 'actions' },
            el('button', { class: 'btn sm', type: 'button', onClick: toggleLang }, state.lang === 'zh' ? 'EN' : '中文'),
            el('button', { class: 'btn sm icon-only', type: 'button', onClick: cycleTheme }, icon(isLightEffective() ? 'moon' : 'sun', 14))
          )
        ),
        el(
          'div',
          { class: 'login-hero' },
          el('img', { class: 'brand-mark', src: 'icon.svg', alt: '' }),
          el('div', { class: 'brand-name' }, 'Palveni Push'),
          el('h1', { class: 'login-title' }, isSetup ? t('setupTitle') : t('loginTitle'))
        ),
        form
      )
    );
  }

  // ---------------------------------------------------------------- 3-Zone Studio

  function renderStudio() {
    const stats = (state.overview && state.overview.stats) || {
      enabledChannels: 0,
      totalChannels: 0,
      enabledSources: 0,
      totalSources: 0,
      deliveries24h: 0,
      succeeded24h: 0,
      failed24h: 0,
    };

    const navItem = (id, iconName, count) =>
      el(
        'button',
        {
          type: 'button',
          class: 'nav-btn' + (state.tab === id ? ' active' : ''),
          onClick: () => {
            state.tab = id;
            render();
          },
        },
        icon(iconName, 17),
        el('span', { class: 'nav-label' }, t(id)),
        count !== undefined ? el('span', { class: 'nav-badge' }, count) : null
      );

    const wan = Boolean(state.auth.allowWanAdmin);
    const sidebar = el(
      'aside',
      { class: 'sidebar' },
      el(
        'div',
        { class: 'brand' },
        el('img', { class: 'brand-mark', src: 'icon.svg', alt: '' }),
        el(
          'div',
          { class: 'brand-text' },
          el('div', { class: 'brand-name' }, 'Palveni Push'),
          el('div', { class: 'brand-ver' }, 'v' + (state.auth.version || '0.1.0'))
        )
      ),
      el(
        'nav',
        { class: 'nav' },
        navItem('overview', 'overview'),
        navItem('channels', 'channels', state.channels.length),
        navItem('sources', 'sources', state.sources.length),
        navItem('deliveries', 'deliveries', state.deliveries.length),
        navItem('settings', 'settings')
      ),
      el(
        'div',
        { class: 'sidebar-foot' },
        el(
          'div',
          { class: 'scope-chip' + (wan ? ' wan' : '') },
          icon(wan ? 'globe' : 'shield', 14),
          el('span', null, wan ? t('wanOpen') : t('lanOnly'))
        ),
        el(
          'div',
          { class: 'foot-actions' },
          el('button', { class: 'btn sm', type: 'button', onClick: toggleLang }, state.lang === 'zh' ? 'EN' : '中文'),
          el('button', { class: 'btn sm icon-only', type: 'button', onClick: cycleTheme }, icon(isLightEffective() ? 'moon' : 'sun', 14)),
          !state.auth.viaGateway
            ? el(
                'button',
                {
                  class: 'btn sm icon-only',
                  type: 'button',
                  title: t('logout'),
                  'aria-label': t('logout'),
                  onClick: async () => {
                    await api('/api/auth/logout', { method: 'POST' }).catch(() => {});
                    saveToken('', false);
                    await refreshAuth();
                  },
                },
                icon('logout', 14)
              )
            : null
        )
      )
    );

    let stage;
    if (state.tab === 'channels') stage = renderChannelsTab();
    else if (state.tab === 'sources') stage = renderSourcesTab();
    else if (state.tab === 'deliveries') stage = renderDeliveriesTab();
    else if (state.tab === 'settings') stage = renderSettingsTab();
    else stage = renderOverviewTab(stats);

    const dock = state.tab === 'deliveries' ? renderInspectorDock() : renderDispatchDock();

    return el(
      'div',
      { class: 'studio-frame' },
      el('div', { class: 'shell' }, sidebar, el('main', { class: 'main' }, stage), dock)
    );
  }

  // ---------------------------------------------------------------- Right Studio Dock (Zone 3)

  function renderDispatchDock() {
    const selectedIds = new Set();
    let chosenLevel = 'info';
    const pillsWrap = el('div', { class: 'check-pills' });
    const rebuildPills = () => {
      pillsWrap.replaceChildren(
        el(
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
        )
      );
      for (const { channel: ch } of state.channels) {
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

    const levelSeg = el('div', { class: 'seg' });
    const rebuildLevels = () => {
      levelSeg.replaceChildren();
      for (const lv of ['info', 'warn', 'error']) {
        levelSeg.appendChild(
          el(
            'button',
            {
              type: 'button',
              class: chosenLevel === lv ? 'active' : '',
              onClick: () => {
                chosenLevel = lv;
                rebuildLevels();
              },
            },
            lv.toUpperCase()
          )
        );
      }
    };
    rebuildLevels();

    const zhPlaceholder = state.lang === 'zh';
    const titleIn = el('input', { type: 'text', placeholder: zhPlaceholder ? 'MoviePilot 刷流日报' : 'MoviePilot daily report' });
    const bodyIn = el('textarea', { placeholder: zhPlaceholder ? '今日上传 256 GB · 运行正常' : 'Uploaded 256 GB today · all systems normal' });
    const urlIn = el('input', { type: 'url', placeholder: 'https://' });
    const sendBtn = el('button', { class: 'btn primary block', type: 'submit' }, icon('channels', 14), t('sendNow'));

    const composer = el(
      'form',
      {
        class: 'dock-section',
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
                level: chosenLevel,
                url: urlIn.value.trim() || null,
              },
            });
            toast(`${t('sentOk')} ${r.report.succeeded}/${r.report.matchedChannels}`);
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
      el('div', { class: 'card-head' }, el('h2', { class: 'card-title' }, icon('channels', 15), t('quickSend')), levelSeg),
      state.channels.length > 0 ? pillsWrap : null,
      el('div', { class: 'field' }, el('label', null, t('title')), titleIn),
      el('div', { class: 'field' }, el('label', null, t('body')), bodyIn),
      el('div', { class: 'field' }, el('label', null, t('linkOpt')), urlIn),
      sendBtn
    );

    const pulses = state.deliveries.slice(0, 5).map((d) =>
      el(
        'div',
        {
          class: 'pulse-item',
          onClick: () => {
            state.selectedDeliveryId = d.id;
            state.tab = 'deliveries';
            render();
          },
        },
        el(
          'div',
          { class: 'pulse-main' },
          el('div', { class: 'pulse-title' }, d.eventTitle || '—'),
          el('div', { class: 'pulse-sub' }, `${d.channelName || d.channelKind} · ${formatTime(d.createdAt)}`)
        ),
        el('span', { class: 'pill ' + (d.status === 'ok' ? 'good' : 'bad') }, d.status === 'ok' ? `${d.latencyMs}ms` : t('statusFailed'))
      )
    );

    const pulseBox = el(
      'section',
      { class: 'dock-section' },
      el(
        'div',
        { class: 'card-head' },
        el('h2', { class: 'card-title' }, icon('deliveries', 15), t('latestPulses')),
        el(
          'button',
          {
            class: 'btn sm ghost',
            type: 'button',
            onClick: () => {
              state.tab = 'deliveries';
              render();
            },
          },
          t('viewAll')
        )
      ),
      pulses.length ? el('div', { class: 'dock-pulse-list' }, pulses) : el('div', { class: 'muted' }, t('noDeliveries'))
    );

    return el('aside', { class: 'dock' }, composer, pulseBox);
  }

  function renderInspectorDock() {
    const item =
      state.deliveries.find((d) => d.id === state.selectedDeliveryId) || state.deliveries[0] || null;

    if (!item) {
      return el(
        'aside',
        { class: 'dock' },
        el(
          'section',
          { class: 'dock-section' },
          el('div', { class: 'card-head' }, el('h2', { class: 'card-title' }, icon('deliveries', 15), t('inspector'))),
          el('div', { class: 'empty-state' }, t('noDeliveries'))
        )
      );
    }

    const retryBtn = el(
      'button',
      {
        class: 'btn primary block',
        type: 'button',
        onClick: async () => {
          retryBtn.disabled = true;
          try {
            const r = await api(`/api/deliveries/${item.id}/retry`, { method: 'POST' });
            if (r.delivery.outcome.ok) toast(t('sentOk'));
            else toast(r.delivery.outcome.error || 'Failed', 'bad');
            await reloadData();
            render();
          } catch (err) {
            toast(err.message, 'bad');
          } finally {
            retryBtn.disabled = false;
          }
        },
      },
      icon('refresh', 14),
      t('retry')
    );

    const transport = [item.requestSummary, item.responseSummary, item.errorText].filter(Boolean).join('\n');

    return el(
      'aside',
      { class: 'dock' },
      el(
        'section',
        { class: 'dock-section' },
        el(
          'div',
          { class: 'card-head' },
          el('h2', { class: 'card-title' }, icon('deliveries', 15), t('inspector')),
          el(
            'span',
            { class: 'pill ' + (item.status === 'ok' ? 'good' : 'bad') },
            item.status === 'ok' ? `${item.latencyMs} ms` : t('statusFailed')
          )
        ),
        el(
          'div',
          { class: 'kv-list' },
          el('div', { class: 'kv-row' }, el('span', { class: 'kv-key' }, t('colTime')), el('span', { class: 'kv-val mono' }, formatTime(item.createdAt))),
          el('div', { class: 'kv-row' }, el('span', { class: 'kv-key' }, t('inbound')), el('span', { class: 'kv-val' }, item.sourceName || '—')),
          el('div', { class: 'kv-row' }, el('span', { class: 'kv-key' }, t('outbound')), el('span', { class: 'kv-val' }, item.channelName || channelLabel(item.channelKind)))
        ),
        el('div', { class: 'code-head' }, el('span', { class: 'kpi-label' }, item.eventTitle || '—')),
        el('pre', { class: 'code-box' }, item.eventBody || item.eventTitle || '—'),
        transport
          ? [
              el('div', { class: 'code-head' }, el('span', { class: 'kpi-label' }, t('reqResp'))),
              el('pre', { class: 'code-box' }, transport),
            ]
          : null,
        retryBtn
      )
    );
  }

  // ---------------------------------------------------------------- Status Helpers

  function channelStatusInfo(ch, clawbot) {
    if (!ch.enabled) return { cls: '', text: t('statusPaused'), detail: '' };
    if (ch.kind === 'clawbot') {
      const activeUser = clawbot && clawbot.users && clawbot.users.find((u) => u.tokenActive);
      if (clawbot && clawbot.status === 'connected' && activeUser) {
        const hrs = Math.max(1, Math.floor(activeUser.expiresInSecs / 3600));
        return { cls: 'good', text: `${activeUser.nickname || 'WeChat'} · ${hrs}h`, detail: activeUser.userId || '' };
      }
      if (clawbot && clawbot.status === 'connected') {
        return { cls: 'warn', text: state.lang === 'zh' ? '待发消息激活' : 'Send msg to activate', detail: '' };
      }
      return { cls: 'warn', text: state.lang === 'zh' ? '未扫码' : 'Unpaired', detail: '' };
    }
    if (ch.status === 'healthy') return { cls: 'good', text: t('statusOk'), detail: summarizeChannelTarget(ch) };
    if (ch.status === 'error') return { cls: 'bad', text: t('statusFailed'), detail: summarizeChannelTarget(ch) };
    return { cls: 'info', text: t('statusIdle'), detail: summarizeChannelTarget(ch) };
  }

  function summarizeChannelTarget(ch) {
    const cfg = ch.config || {};
    if (ch.kind === 'ntfy' && cfg.topic) return `${cfg.serverUrl || 'https://ntfy.sh'} / ${cfg.topic}`;
    if (ch.kind === 'telegram' && cfg.chatId) return `Chat ${cfg.chatId}`;
    if (ch.kind === 'wecom_app' && cfg.corpid) return `${cfg.corpid} · #${cfg.agentid || ''}`;
    if (ch.kind === 'openclaw' && cfg.gatewayUrl) return `${cfg.gatewayUrl} (${cfg.targetChannel || 'default'})`;
    if (ch.kind === 'webhook' && cfg.url) return cfg.url;
    if (ch.kind === 'bark') return cfg.serverUrl || 'https://api.day.app';
    if (ch.kind === 'jotby') return cfg.source ? `push.palveni.com · ${cfg.source}` : 'push.palveni.com · E2EE';
    return '';
  }

  // ---------------------------------------------------------------- Tab 1: Overview

  function renderOverviewTab(stats) {
    const chPct = stats.totalChannels > 0 ? Math.round((stats.enabledChannels / stats.totalChannels) * 100) : 0;
    const srPct = stats.totalSources > 0 ? Math.round((stats.enabledSources / stats.totalSources) * 100) : 0;
    const rateNum = stats.deliveries24h > 0 ? Math.round((stats.succeeded24h / stats.deliveries24h) * 100) : null;

    const kpis = el(
      'section',
      { class: 'kpi-grid' },
      kpiCard(t('activeChannels'), stats.enabledChannels, '/ ' + stats.totalChannels, 'channels', '', chPct, ''),
      kpiCard(t('activeSources'), stats.enabledSources, '/ ' + stats.totalSources, 'sources', 'info', srPct, 'info'),
      kpiCard(
        t('vol24h'),
        stats.deliveries24h,
        stats.failed24h > 0 ? `${stats.failed24h} err` : null,
        'deliveries',
        'amber',
        stats.deliveries24h > 0 ? 100 : 0,
        ''
      ),
      kpiCard(
        t('successRate'),
        rateNum !== null ? rateNum + '%' : '—',
        null,
        'shield',
        'good',
        rateNum !== null ? rateNum : 0,
        'good',
        rateNum !== null && rateNum >= 95
      )
    );

    const srMini = state.sources.length
      ? state.sources.map((sr) => {
          const spec = presetSpec(sr.preset);
          const hookUrl = `${baseOrigin()}/hook/${sr.token}`;
          return el(
            'div',
            { class: 'mini-item' },
            platBadge(spec.icon, spec.tone, true),
            el(
              'div',
              { class: 'mini-info' },
              el('div', { class: 'mini-title' }, sr.name),
              el('div', { class: 'mini-meta' }, `/hook/${sr.token.slice(0, 14)}… · ${t('receivedCount', { n: sr.totalReceived || 0 })}`)
            ),
            el('button', { class: 'btn sm icon-only', type: 'button', 'aria-label': t('copy'), onClick: () => copyText(hookUrl) }, icon('copy', 13)),
            el('button', { class: 'btn sm icon-only', type: 'button', 'aria-label': t('guide'), onClick: () => openSourceGuideModal(sr, hookUrl) }, icon('code', 13))
          );
        })
      : ['moviepilot', 'nastool', 'qinglong'].map((pv) => {
          const p = presetSpec(pv);
          return el(
            'button',
            { type: 'button', class: 'catalog-tile', onClick: () => openSourceModal(null, p.value) },
            platBadge(p.icon, p.tone, true),
            el('div', { class: 'tile-body' }, el('span', { class: 'tile-name' }, state.lang === 'zh' ? p.zh : p.en), el('span', { class: 'tile-tag' }, p.tag)),
            el('span', { class: 'tile-plus' }, icon('plus', 14))
          );
        });

    const chMini = state.channels.length
      ? state.channels.map(({ channel: ch, clawbot }) => {
          const spec = channelSpec(ch.kind);
          const st = channelStatusInfo(ch, clawbot);
          return el(
            'div',
            { class: 'mini-item' },
            platBadge(spec.icon, spec.tone, true),
            el(
              'div',
              { class: 'mini-info' },
              el('div', { class: 'mini-title' }, ch.name),
              el('div', { class: 'mini-meta' }, st.detail || channelLabel(ch.kind))
            ),
            el('span', { class: 'pill ' + st.cls }, st.text),
            ch.kind === 'clawbot'
              ? el('button', { class: 'btn sm icon-only', type: 'button', 'aria-label': t('qrBind'), onClick: () => openClawbotQrModal(ch) }, icon('qr', 13))
              : el('button', { class: 'btn sm icon-only', type: 'button', 'aria-label': t('edit'), onClick: () => openChannelModal(ch) }, icon('edit', 13))
          );
        })
      : ['jotby', 'clawbot', 'wecom_bot'].map((kv) => {
          const c = channelSpec(kv);
          return el(
            'button',
            { type: 'button', class: 'catalog-tile', onClick: () => openChannelModal(null, c.kind) },
            platBadge(c.icon, c.tone, true),
            el('div', { class: 'tile-body' }, el('span', { class: 'tile-name' }, state.lang === 'zh' ? c.zh : c.en), el('span', { class: 'tile-tag' }, c.tag)),
            el('span', { class: 'tile-plus' }, icon('plus', 14))
          );
        });

    const topology = el(
      'section',
      { class: 'card' },
      el('div', { class: 'card-head' }, el('h2', { class: 'card-title' }, icon('bolt', 15), t('routingMatrix'))),
      el(
        'div',
        { class: 'topology-board' },
        el(
          'div',
          { class: 'topo-col' },
          el(
            'div',
            { class: 'topo-col-head' },
            el('span', null, `${t('inbound')} (${state.sources.length})`),
            el('button', { class: 'btn sm ghost', type: 'button', onClick: () => openSourceModal(null) }, icon('plus', 13))
          ),
          srMini
        ),
        el(
          'div',
          { class: 'topo-bridge' },
          el('div', { class: 'hub-core' }, el('img', { src: 'icon.svg', alt: '' })),
          el('span', { class: 'hub-tag' }, 'E2EE · Fan-out')
        ),
        el(
          'div',
          { class: 'topo-col' },
          el(
            'div',
            { class: 'topo-col-head' },
            el('span', null, `${t('outbound')} (${state.channels.length})`),
            el('button', { class: 'btn sm ghost', type: 'button', onClick: () => openChannelModal(null) }, icon('plus', 13))
          ),
          chMini
        )
      )
    );

    const recent = el(
      'section',
      { class: 'card flush' },
      el(
        'div',
        { class: 'card-head' },
        el('h2', { class: 'card-title' }, icon('deliveries', 15), t('recentDeliveries')),
        el(
          'button',
          {
            class: 'btn sm ghost',
            type: 'button',
            onClick: () => {
              state.tab = 'deliveries';
              render();
            },
          },
          t('viewAll')
        )
      ),
      renderDeliveryTable(state.deliveries.slice(0, 10), false)
    );

    const topbar = el(
      'header',
      { class: 'topbar' },
      el('div', { class: 'topbar-title' }, el('h1', null, t('overview'))),
      el(
        'div',
        { class: 'actions' },
        el('button', { class: 'btn', type: 'button', onClick: () => openSourceModal(null) }, icon('plus', 14), t('addSource')),
        el('button', { class: 'btn primary', type: 'button', onClick: () => openChannelModal(null) }, icon('plus', 14), t('addChannel')),
        el(
          'button',
          {
            class: 'btn icon-only',
            type: 'button',
            'aria-label': 'Refresh',
            onClick: async () => {
              await reloadData();
              render();
            },
          },
          icon('refresh', 15)
        )
      )
    );

    return [topbar, kpis, topology, recent];
  }

  function meterSvg(pct, cls) {
    const clamped = Math.max(0, Math.min(100, Number(pct) || 0));
    const svg = document.createElementNS(SVG_NS, 'svg');
    svg.setAttribute('class', 'meter-svg');
    svg.setAttribute('viewBox', '0 0 100 5');
    svg.setAttribute('preserveAspectRatio', 'none');
    svg.setAttribute('aria-hidden', 'true');
    const track = document.createElementNS(SVG_NS, 'rect');
    track.setAttribute('class', 'meter-track');
    track.setAttribute('width', '100');
    track.setAttribute('height', '5');
    track.setAttribute('rx', '2.5');
    svg.appendChild(track);
    if (clamped > 0) {
      const bar = document.createElementNS(SVG_NS, 'rect');
      bar.setAttribute('class', 'meter-bar' + (cls ? ' ' + cls : ''));
      bar.setAttribute('width', String(clamped));
      bar.setAttribute('height', '5');
      bar.setAttribute('rx', '2.5');
      svg.appendChild(bar);
    }
    return svg;
  }

  function kpiCard(label, value, sub, iconName, glyphCls, meterPct, meterCls, goodText = false) {
    return el(
      'div',
      { class: 'card kpi-card' },
      el(
        'div',
        { class: 'kpi-top' },
        el('span', { class: 'kpi-label' }, label),
        el('span', { class: 'kpi-glyph' + (glyphCls ? ' ' + glyphCls : '') }, icon(iconName, 15))
      ),
      el('div', { class: 'kpi-val' + (goodText ? ' good-text' : '') }, value, sub ? el('small', null, sub) : null),
      meterSvg(meterPct, meterCls)
    );
  }

  // ---------------------------------------------------------------- Tab 2: Channels

  function renderChannelsTab() {
    const cards = state.channels.map(({ channel: ch, clawbot }) => {
      const spec = channelSpec(ch.kind);
      const st = channelStatusInfo(ch, clawbot);

      const toggleBtn = el('button', {
        type: 'button',
        role: 'switch',
        class: 'switch',
        'aria-checked': String(Boolean(ch.enabled)),
        'aria-label': t('enabled'),
        onClick: async () => {
          toggleBtn.disabled = true;
          try {
            await api(`/api/channels/${ch.id}`, {
              method: 'PUT',
              body: { name: ch.name, kind: ch.kind, config: ch.config || {}, enabled: !ch.enabled },
            });
            await reloadData();
            render();
          } catch (err) {
            toast(err.message, 'bad');
            toggleBtn.disabled = false;
          }
        },
      });

      return el(
        'article',
        { class: 'card entity-card' + (ch.enabled ? '' : ' paused') },
        el(
          'div',
          { class: 'entity-top' },
          platBadge(spec.icon, spec.tone),
          el(
            'div',
            { class: 'entity-meta' },
            el('h3', { class: 'entity-name' }, ch.name),
            el('div', { class: 'entity-sub' }, el('span', null, channelLabel(ch.kind)))
          ),
          toggleBtn
        ),
        el(
          'div',
          { class: 'entity-mid' },
          el(
            'div',
            { class: 'entity-status-row' },
            el('span', { class: 'pill ' + st.cls }, st.text),
            st.detail ? el('span', { class: 'entity-detail', title: st.detail }, st.detail) : null
          ),
          ch.lastError ? el('div', { class: 'entity-err', title: ch.lastError }, ch.lastError) : null
        ),
        el(
          'div',
          { class: 'entity-foot' },
          ch.kind === 'clawbot'
            ? el(
                'button',
                { class: 'btn sm primary spacer', type: 'button', onClick: () => openClawbotQrModal(ch) },
                icon('qr', 13),
                t('qrBind')
              )
            : el('span', { class: 'spacer' }),
          el(
            'button',
            {
              class: 'btn sm',
              type: 'button',
              onClick: async (e) => {
                const btn = e.currentTarget;
                btn.disabled = true;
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
                  btn.disabled = false;
                }
              },
            },
            icon('play', 12),
            t('test')
          ),
          el('button', { class: 'btn sm', type: 'button', onClick: () => openChannelModal(ch) }, icon('edit', 12), t('edit')),
          el(
            'button',
            {
              class: 'btn sm danger icon-only',
              type: 'button',
              'aria-label': t('del'),
              onClick: () =>
                confirmDelete(ch.name, async () => {
                  await api(`/api/channels/${ch.id}`, { method: 'DELETE' });
                  toast(t('deleted'));
                  await reloadData();
                  render();
                }),
            },
            icon('trash', 13)
          )
        )
      );
    });

    const groups = ['catDirect', 'catTeam', 'catDev'].map((gKey) =>
      el(
        'div',
        null,
        el('div', { class: 'section-label' }, t(gKey)),
        el(
          'div',
          { class: 'catalog-grid' },
          CHANNEL_TYPES.filter((c) => c.group === gKey).map((c) =>
            el(
              'button',
              { type: 'button', class: 'catalog-tile', onClick: () => openChannelModal(null, c.kind) },
              platBadge(c.icon, c.tone, true),
              el(
                'div',
                { class: 'tile-body' },
                el('span', { class: 'tile-name' }, state.lang === 'zh' ? c.zh : c.en),
                el('span', { class: 'tile-tag' }, c.tag)
              ),
              el('span', { class: 'tile-plus' }, icon('plus', 14))
            )
          )
        )
      )
    );

    return [
      el(
        'header',
        { class: 'topbar' },
        el('div', { class: 'topbar-title' }, el('h1', null, t('channels')), el('span', { class: 'count-chip' }, state.channels.length)),
        el('div', { class: 'actions' }, el('button', { class: 'btn primary', type: 'button', onClick: () => openChannelModal(null) }, icon('plus', 14), t('addChannel')))
      ),
      cards.length ? el('section', { class: 'entity-grid' }, cards) : null,
      el('section', { class: 'catalog-groups' }, groups),
    ];
  }

  function openChannelModal(existing, initialKind = 'jotby') {
    let chosenKind = existing ? existing.kind : initialKind;
    const nameIn = el('input', { type: 'text', value: existing ? existing.name : '' });
    const enabledIn = el('input', { type: 'checkbox', checked: existing ? existing.enabled : true });
    const dynamicFields = el('div');
    const kindGrid = el('div', { class: 'kind-grid' });
    let fieldInputs = {};

    const renderDynamic = () => {
      dynamicFields.replaceChildren();
      fieldInputs = {};
      const spec = channelSpec(chosenKind);
      if (!existing) nameIn.placeholder = state.lang === 'zh' ? spec.zh : spec.en;
      for (const f of spec.fields) {
        const curVal = existing && existing.config && existing.config[f.key] !== undefined ? String(existing.config[f.key]) : '';
        const inp = el('input', {
          type: f.secret && curVal === '***' ? 'password' : 'text',
          value: curVal,
          placeholder: f.placeholder || '',
          autocomplete: 'off',
        });
        fieldInputs[f.key] = inp;
        dynamicFields.appendChild(el('div', { class: 'field' }, el('label', null, state.lang === 'zh' ? f.zh : f.en), inp));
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
            platBadge(c.icon, c.tone, true),
            el('span', null, state.lang === 'zh' ? c.zh : c.en)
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

    openModal(
      existing ? t('editChannel') : t('addChannel'),
      body,
      [el('button', { class: 'btn', type: 'button', onClick: closeModal }, t('cancel')), saveBtn],
      false,
      nameIn
    );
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
    const box = el('div', { class: 'qr-stage' }, el('div', { class: 'empty-state' }, '...'));
    const closeBtn = el('button', { class: 'btn primary', type: 'button', onClick: closeModal }, t('close'));
    openModal(`${ch.name} · ${t('qrBind')}`, box, [closeBtn], true, closeBtn);

    const updateView = (sess) => {
      box.replaceChildren();
      if (sess.status === 'connected') {
        box.appendChild(el('div', { class: 'pill good' }, t('qrConnected')));
        if (sess.users && sess.users.length) {
          const list = el('div', { class: 'qr-users' });
          for (const u of sess.users) {
            const hrs = Math.floor(u.expiresInSecs / 3600);
            list.appendChild(el('div', { class: 'code-box' }, `${u.nickname || u.userId} · ${u.tokenActive ? `${hrs}h active` : 'expired'}`));
          }
          box.appendChild(list);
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
      if (sess.qrSvg) box.appendChild(renderSafeSvg(sess.qrSvg));
      box.appendChild(el('p', { class: 'muted' }, t('qrScanPrompt')));
      if (sess.error) box.appendChild(el('div', { class: 'entity-err' }, sess.error));
      box.appendChild(el('button', { class: 'btn sm', type: 'button', onClick: startQr }, icon('refresh', 13), t('qrRefresh')));
    };

    const startQr = async () => {
      try {
        const r = await api(`/api/clawbot/${ch.id}/login/start`, { method: 'POST' });
        updateView(r.session);
      } catch (err) {
        box.replaceChildren(el('div', { class: 'entity-err' }, err.message));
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
          if (r.session.status === 'connected') await reloadData();
        }
      } catch {
        // ignore transient poll error
      }
    }, 2500);
  }

  // ---------------------------------------------------------------- Tab 3: Sources

  function renderSourcesTab() {
    const cards = state.sources.map((sr) => {
      const spec = presetSpec(sr.preset);
      const hookUrl = `${baseOrigin()}/hook/${sr.token}`;
      const routePills =
        sr.channelIds.length === 0
          ? [el('span', { class: 'pill info plain' }, t('allEnabled'))]
          : sr.channelIds
              .map((id) => {
                const hit = state.channels.find((c) => c.channel.id === id);
                return hit ? el('span', { class: 'pill plain' }, hit.channel.name) : null;
              })
              .filter(Boolean);

      const toggleBtn = el('button', {
        type: 'button',
        role: 'switch',
        class: 'switch',
        'aria-checked': String(Boolean(sr.enabled)),
        'aria-label': t('enabled'),
        onClick: async () => {
          toggleBtn.disabled = true;
          try {
            await api(`/api/sources/${sr.id}`, {
              method: 'PUT',
              body: {
                name: sr.name,
                preset: sr.preset,
                channelIds: sr.channelIds,
                titlePrefix: sr.titlePrefix || '',
                keywordFilter: sr.keywordFilter || '',
                hmacSecret: sr.hmacSecret || null,
                rateLimitPerMin: sr.rateLimitPerMin || 60,
                enabled: !sr.enabled,
              },
            });
            await reloadData();
            render();
          } catch (err) {
            toast(err.message, 'bad');
            toggleBtn.disabled = false;
          }
        },
      });

      return el(
        'article',
        { class: 'card entity-card' + (sr.enabled ? '' : ' paused') },
        el(
          'div',
          { class: 'entity-top' },
          platBadge(spec.icon, spec.tone),
          el(
            'div',
            { class: 'entity-meta' },
            el('h3', { class: 'entity-name' }, sr.name),
            el(
              'div',
              { class: 'entity-sub' },
              el('span', null, presetLabel(sr.preset)),
              el('span', { class: 'mono' }, t('receivedCount', { n: sr.totalReceived || 0 }))
            )
          ),
          toggleBtn
        ),
        el(
          'div',
          { class: 'entity-mid' },
          el(
            'div',
            { class: 'endpoint-bar' },
            el('span', { class: 'endpoint-url', title: hookUrl }, hookUrl),
            el('button', { class: 'btn sm icon-only', type: 'button', 'aria-label': t('copy'), onClick: () => copyText(hookUrl) }, icon('copy', 13))
          ),
          el('div', { class: 'route-row' }, routePills.length ? routePills : el('span', { class: 'pill plain' }, t('allEnabled')))
        ),
        el(
          'div',
          { class: 'entity-foot' },
          el(
            'button',
            { class: 'btn sm primary spacer', type: 'button', onClick: () => openSourceGuideModal(sr, hookUrl) },
            icon('code', 13),
            t('guide')
          ),
          el(
            'button',
            {
              class: 'btn sm',
              type: 'button',
              onClick: async (e) => {
                const btn = e.currentTarget;
                btn.disabled = true;
                try {
                  const r = await api(`/api/sources/${sr.id}/test`, { method: 'POST' });
                  toast(`${t('sentOk')} ${r.report.succeeded}/${r.report.matchedChannels}`);
                  await reloadData();
                  render();
                } catch (err) {
                  toast(err.message, 'bad');
                } finally {
                  btn.disabled = false;
                }
              },
            },
            icon('play', 12),
            t('simulate')
          ),
          el('button', { class: 'btn sm', type: 'button', onClick: () => openSourceModal(sr) }, icon('edit', 12), t('edit')),
          el(
            'button',
            {
              class: 'btn sm danger icon-only',
              type: 'button',
              'aria-label': t('del'),
              onClick: () =>
                confirmDelete(sr.name, async () => {
                  await api(`/api/sources/${sr.id}`, { method: 'DELETE' });
                  toast(t('deleted'));
                  await reloadData();
                  render();
                }),
            },
            icon('trash', 13)
          )
        )
      );
    });

    const groups = ['catMedia', 'catOps'].map((gKey) =>
      el(
        'div',
        null,
        el('div', { class: 'section-label' }, t(gKey)),
        el(
          'div',
          { class: 'catalog-grid' },
          SOURCE_PRESETS.filter((p) => p.group === gKey).map((p) =>
            el(
              'button',
              { type: 'button', class: 'catalog-tile', onClick: () => openSourceModal(null, p.value) },
              platBadge(p.icon, p.tone, true),
              el(
                'div',
                { class: 'tile-body' },
                el('span', { class: 'tile-name' }, state.lang === 'zh' ? p.zh : p.en),
                el('span', { class: 'tile-tag' }, p.tag)
              ),
              el('span', { class: 'tile-plus' }, icon('plus', 14))
            )
          )
        )
      )
    );

    return [
      el(
        'header',
        { class: 'topbar' },
        el('div', { class: 'topbar-title' }, el('h1', null, t('sources')), el('span', { class: 'count-chip' }, state.sources.length)),
        el('div', { class: 'actions' }, el('button', { class: 'btn primary', type: 'button', onClick: () => openSourceModal(null) }, icon('plus', 14), t('addSource')))
      ),
      cards.length ? el('section', { class: 'entity-grid wide' }, cards) : null,
      el('section', { class: 'catalog-groups' }, groups),
    ];
  }

  function openSourceModal(existing, initialPreset = 'moviepilot') {
    const startSpec = presetSpec(existing ? existing.preset : initialPreset);
    const presetSel = el(
      'select',
      null,
      SOURCE_PRESETS.map((p) =>
        el(
          'option',
          { value: p.value, selected: existing ? existing.preset === p.value : p.value === initialPreset },
          state.lang === 'zh' ? p.zh : p.en
        )
      )
    );
    const nameIn = el('input', {
      type: 'text',
      value: existing ? existing.name : state.lang === 'zh' ? startSpec.defaultNameZh : startSpec.en,
    });
    presetSel.addEventListener('change', () => {
      if (!existing) {
        const hit = presetSpec(presetSel.value);
        nameIn.value = state.lang === 'zh' ? hit.defaultNameZh : hit.en;
      }
    });

    const chosenChannels = new Set(existing ? existing.channelIds : []);
    const chPills = el('div', { class: 'check-pills' });
    const renderChPills = () => {
      chPills.replaceChildren(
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
      for (const { channel: ch } of state.channels) {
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
      el('div', { class: 'row-fields' }, el('div', { class: 'field' }, el('label', null, t('preset')), presetSel), el('div', { class: 'field' }, el('label', null, t('name')), nameIn)),
      el('div', { class: 'field' }, el('label', null, t('routeTo')), chPills),
      el('div', { class: 'row-fields' }, el('div', { class: 'field' }, el('label', null, t('titlePrefix')), prefixIn), el('div', { class: 'field' }, el('label', null, t('rateLimit')), rateIn)),
      el('div', { class: 'row-fields' }, el('div', { class: 'field' }, el('label', null, t('keywordFilter')), filterIn), el('div', { class: 'field' }, el('label', null, t('hmacSecret')), hmacIn)),
      el('label', { class: 'check-row' }, enabledIn, t('enabled'))
    );

    openModal(
      existing ? t('editSource') : t('addSource'),
      body,
      [el('button', { class: 'btn', type: 'button', onClick: closeModal }, t('cancel')), saveBtn],
      false,
      nameIn
    );
  }

  function openSourceGuideModal(sr, hookUrl) {
    const spec = presetSpec(sr.preset);
    const urlIn = el('input', { type: 'text', value: hookUrl, readonly: true });
    const copyUrlBtn = el('button', { class: 'btn primary sm', type: 'button', onClick: () => copyText(hookUrl) }, icon('copy', 12), t('copy'));
    const curlCmd = `curl -X POST '${hookUrl}' \\\n  -H 'Content-Type: application/json' \\\n  -d '{"title":"刷流日报","text":"今日上传 240 GB"}'`;

    const body = el(
      'div',
      null,
      el('div', { class: 'code-head' }, el('span', { class: 'kpi-label' }, 'POST ' + t('webhookUrl'))),
      el('div', { class: 'copy-line' }, urlIn, copyUrlBtn),
      el(
        'div',
        { class: 'code-head' },
        el('span', { class: 'kpi-label' }, t('bodyTemplate')),
        spec.template.startsWith('{')
          ? el('button', { class: 'btn sm', type: 'button', onClick: () => copyText(spec.template) }, icon('copy', 12), t('copy'))
          : null
      ),
      el('pre', { class: 'code-box' }, spec.template),
      el(
        'div',
        { class: 'code-head' },
        el('span', { class: 'kpi-label' }, 'cURL'),
        el('button', { class: 'btn sm', type: 'button', onClick: () => copyText(curlCmd) }, icon('copy', 12), t('copy'))
      ),
      el('pre', { class: 'code-box' }, curlCmd)
    );

    openModal(
      `${sr.name} · ${t('guide')}`,
      body,
      [
        el(
          'button',
          {
            class: 'btn danger sm spacer',
            type: 'button',
            onClick: async () => {
              const r = await api(`/api/sources/${sr.id}/rotate`, { method: 'POST' });
              await reloadData();
              render();
              openSourceGuideModal(r.source, `${baseOrigin()}/hook/${r.source.token}`);
            },
          },
          icon('refresh', 12),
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
                toast(`${t('sentOk')} ${r.report.succeeded}/${r.report.matchedChannels}`);
                await reloadData();
                render();
              } catch (err) {
                toast(err.message, 'bad');
              }
            },
          },
          icon('play', 12),
          t('simulate')
        ),
        el('button', { class: 'btn primary', type: 'button', onClick: closeModal }, t('close')),
      ],
      false,
      copyUrlBtn
    );
  }

  // ---------------------------------------------------------------- Tab 4: Deliveries

  function filterDeliveries() {
    const q = state.deliveryQuery.trim().toLowerCase();
    return state.deliveries.filter((d) => {
      if (state.deliveryStatusFilter === 'ok' && d.status !== 'ok') return false;
      if (state.deliveryStatusFilter === 'failed' && d.status === 'ok') return false;
      if (state.deliveryChannelFilter !== 'all' && d.channelId !== state.deliveryChannelFilter) return false;
      if (!q) return true;
      return `${d.eventTitle || ''} ${d.eventBody || ''} ${d.sourceName || ''} ${d.channelName || ''} ${d.errorText || ''}`
        .toLowerCase()
        .includes(q);
    });
  }

  function renderDeliveriesTab() {
    const filtered = filterDeliveries();

    const segBtn = (val, label) =>
      el(
        'button',
        {
          type: 'button',
          class: state.deliveryStatusFilter === val ? 'active' : '',
          onClick: () => {
            state.deliveryStatusFilter = val;
            render();
          },
        },
        label
      );

    const chSelect = el(
      'select',
      {
        class: 'filter-select',
        onChange: (e) => {
          state.deliveryChannelFilter = e.target.value;
          render();
        },
      },
      el('option', { value: 'all', selected: state.deliveryChannelFilter === 'all' }, t('allEnabled')),
      state.channels.map(({ channel: ch }) =>
        el('option', { value: ch.id, selected: state.deliveryChannelFilter === ch.id }, ch.name)
      )
    );

    const tableHost = el('div', null, renderDeliveryTable(filtered, true));
    const searchIn = el('input', {
      type: 'search',
      class: 'search-input',
      value: state.deliveryQuery,
      placeholder: t('searchPlaceholder'),
      onInput: (e) => {
        state.deliveryQuery = e.target.value;
        tableHost.replaceChildren(renderDeliveryTable(filterDeliveries(), true));
      },
    });

    const topbar = el(
      'header',
      { class: 'topbar' },
      el('div', { class: 'topbar-title' }, el('h1', null, t('deliveries')), el('span', { class: 'count-chip' }, filtered.length)),
      el(
        'div',
        { class: 'filter-bar' },
        el('div', { class: 'seg' }, segBtn('all', t('filterAll')), segBtn('ok', t('statusOk')), segBtn('failed', t('statusFailed'))),
        chSelect,
        searchIn,
        el(
          'button',
          {
            class: 'btn icon-only',
            type: 'button',
            'aria-label': 'Refresh',
            onClick: async () => {
              await reloadData();
              render();
            },
          },
          icon('refresh', 15)
        )
      )
    );

    return [topbar, el('section', { class: 'card flush' }, tableHost)];
  }

  function renderDeliveryTable(items, selectable = false) {
    if (!items || !items.length) {
      return el(
        'div',
        { class: 'empty-state' },
        el('div', { class: 'empty-icon' }, icon('deliveries', 18)),
        el('span', null, t('noDeliveries'))
      );
    }
    const rows = items.map((d) =>
      el(
        'tr',
        {
          class: selectable && state.selectedDeliveryId === d.id ? 'selected' : '',
          onClick: () => {
            state.selectedDeliveryId = d.id;
            if (!selectable) state.tab = 'deliveries';
            render();
          },
        },
        el('td', { class: 'mono muted', 'data-label': t('colTime') }, formatTime(d.createdAt)),
        el(
          'td',
          { class: 'event-cell' },
          el('div', { class: 'event-title' }, d.eventTitle || '—'),
          d.errorText
            ? el('div', { class: 'err-text' }, d.errorText)
            : d.eventBody
              ? el('div', { class: 'event-sub' }, d.eventBody)
              : null
        ),
        el(
          'td',
          { 'data-label': t('colFlow') },
          el(
            'div',
            { class: 'flow-cell' },
            el('span', { class: 'muted' }, d.sourceName || '—'),
            el('span', { class: 'flow-arrow' }, '→'),
            el('strong', null, d.channelName || channelLabel(d.channelKind))
          )
        ),
        el(
          'td',
          { 'data-label': t('colStatus') },
          el(
            'span',
            { class: 'pill ' + (d.status === 'ok' ? 'good' : 'bad') },
            d.status === 'ok' ? `${d.latencyMs} ms` : t('statusFailed')
          )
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
                e.stopPropagation();
                const btn = e.currentTarget;
                btn.disabled = true;
                try {
                  const r = await api(`/api/deliveries/${d.id}/retry`, { method: 'POST' });
                  if (r.delivery.outcome.ok) toast(t('sentOk'));
                  else toast(r.delivery.outcome.error || 'Failed', 'bad');
                  await reloadData();
                  render();
                } catch (err) {
                  toast(err.message, 'bad');
                } finally {
                  btn.disabled = false;
                }
              },
            },
            icon('refresh', 12),
            t('retry')
          )
        )
      )
    );
    return el(
      'div',
      { class: 'table-region', tabindex: '0', role: 'region', 'aria-label': t('deliveries') },
      el(
        'table',
        null,
        el(
          'thead',
          null,
          el(
            'tr',
            null,
            el('th', null, t('colTime')),
            el('th', null, t('colEvent')),
            el('th', null, t('colFlow')),
            el('th', null, t('colStatus')),
            el('th', { class: 'right' }, '')
          )
        ),
        el('tbody', null, rows)
      )
    );
  }

  // ---------------------------------------------------------------- Tab 5: Settings

  function renderSettingsTab() {
    const cliSnippet = `JOTBY_PUSH_URL='https://push.palveni.com/p/...#...' \\\n  palp send --title "刷流汇总" --body "今日上传 256 GB"`;

    const runtimeCard = el(
      'section',
      { class: 'card' },
      el('div', { class: 'card-head' }, el('h2', { class: 'card-title' }, icon('bolt', 15), t('gatewayInfo'))),
      el(
        'div',
        { class: 'kv-list' },
        el('div', { class: 'kv-row' }, el('span', { class: 'kv-key' }, t('version')), el('span', { class: 'kv-val mono' }, 'v' + (state.auth.version || '0.1.0'))),
        el(
          'div',
          { class: 'kv-row' },
          el('span', { class: 'kv-key' }, t('adminScope')),
          el('span', { class: 'pill ' + (state.auth.allowWanAdmin ? 'warn' : 'good') }, state.auth.allowWanAdmin ? t('wanOpen') : t('lanOnly'))
        ),
        el('div', { class: 'kv-row' }, el('span', { class: 'kv-key' }, t('webhookOrigin')), el('span', { class: 'kv-val mono' }, baseOrigin()))
      ),
      el(
        'div',
        { class: 'code-head' },
        el('span', { class: 'kpi-label' }, t('cliPush')),
        el('button', { class: 'btn sm', type: 'button', onClick: () => copyText(cliSnippet) }, icon('copy', 12), t('copy'))
      ),
      el('pre', { class: 'code-box' }, cliSnippet)
    );

    const themeBtn = (val, label) =>
      el(
        'button',
        {
          type: 'button',
          class: state.theme === val ? 'active' : '',
          onClick: () => {
            applyTheme(val);
            render();
          },
        },
        label
      );

    const langBtn = (val, label) =>
      el(
        'button',
        {
          type: 'button',
          class: state.lang === val ? 'active' : '',
          onClick: () => {
            state.lang = val;
            localStorage.setItem(LANG_KEY, val);
            document.documentElement.lang = val === 'zh' ? 'zh-CN' : 'en';
            render();
          },
        },
        label
      );

    const prefCard = el(
      'section',
      { class: 'card' },
      el('div', { class: 'card-head' }, el('h2', { class: 'card-title' }, icon('sun', 15), t('preferences'))),
      el(
        'div',
        { class: 'kv-list' },
        el(
          'div',
          { class: 'kv-row' },
          el('span', { class: 'kv-key' }, t('theme')),
          el('div', { class: 'seg' }, themeBtn('dark', t('themeDark')), themeBtn('light', t('themeLight')), themeBtn('auto', t('themeAuto')))
        ),
        el(
          'div',
          { class: 'kv-row' },
          el('span', { class: 'kv-key' }, t('language')),
          el('div', { class: 'seg' }, langBtn('zh', '简体中文'), langBtn('en', 'English'))
        )
      )
    );

    const hiddenUser = el('input', {
      type: 'text',
      name: 'username',
      value: 'admin',
      autocomplete: 'username',
      tabindex: '-1',
      'aria-hidden': 'true',
      class: 'sr-only',
      readonly: true,
    });
    const curIn = el('input', { type: 'password', autocomplete: 'current-password' });
    const nextIn = el('input', { type: 'password', autocomplete: 'new-password' });
    const pwBtn = el('button', { class: 'btn primary block', type: 'submit' }, t('updatePw'));

    const pwCard = !state.auth.viaGateway
      ? el(
          'form',
          {
            class: 'card',
            onSubmit: async (e) => {
              e.preventDefault();
              pwBtn.disabled = true;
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
                pwBtn.disabled = false;
              }
            },
          },
          hiddenUser,
          el('div', { class: 'card-head' }, el('h2', { class: 'card-title' }, icon('lock', 15), t('changePw'))),
          el('div', { class: 'field' }, el('label', null, t('currentPassword')), curIn),
          el('div', { class: 'field' }, el('label', null, t('newPassword')), nextIn),
          pwBtn
        )
      : null;

    return [
      el('header', { class: 'topbar' }, el('div', { class: 'topbar-title' }, el('h1', null, t('settings')))),
      el('div', { class: 'settings-grid' }, runtimeCard, prefCard, pwCard),
    ];
  }

  refreshAuth().catch((err) => {
    $app.replaceChildren(el('div', { class: 'empty-state' }, el('div', { class: 'entity-err' }, err.message)));
  });
})();
