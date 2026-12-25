'use strict';

const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);

const BUILTIN = {
  codex: { name: 'Codex', short: 'Codex', logo: 'codex', color: '#6ea8ff' },
  opencode: { name: 'OpenCode', short: 'OpenCode', logo: 'opencode', color: '#c9c9d4' },
  openrouter: { name: 'OpenRouter', short: 'OpenRouter', logo: 'openrouter', color: '#9b8cff' },
  nvidia: { name: 'NVIDIA', short: 'NVIDIA', logo: 'nvidia', color: '#76b900' },
  free: { name: T('Шлюз бесплатных моделей'), short: T('Шлюз'), logo: 'huggingface', color: '#3ddc97' },
};
const ICONS = {
  home: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="3" y="3" width="8" height="8" rx="2"/><rect x="13" y="3" width="8" height="8" rx="2"/><rect x="3" y="13" width="8" height="8" rx="2"/><rect x="13" y="13" width="8" height="8" rx="2"/></svg>',
  all: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h10"/></svg>',
  hubs: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="6" r="3"/><circle cx="5" cy="18" r="2.5"/><circle cx="19" cy="18" r="2.5"/><path d="M10 8.5 6 15.5M14 8.5l4 7"/></svg>',
  tasks: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m4 6 2 2 3-4M4 16l2 2 3-4M13 6h7M13 16h7"/></svg>',
  menu: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 7h16M4 12h16M4 17h16"/></svg>',
  chats: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3"/><path d="M9 4v16M15 4v16"/></svg>',
  settings: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 7h10M18 7h2M4 17h2M10 17h10"/><circle cx="16" cy="7" r="2.4"/><circle cx="8" cy="17" r="2.4"/></svg>',
};
const ROW = 72;
const STATE = { busy: T('работает'), open: T('открыта'), done: T('завершена') };

const S = {
  sessions: null, found: { claude: ['claude'], codex: true, opencode: false }, settings: { theme: 'oled', sharp: false, themes: [], providers: [], hubs: [], limits: {} }, models: {}, tasks: [], plugins: {}, accounts: null, accountState: {}, scan: null,
  view: 'home', filter: 'all', query: '', subs: false, shown: [], jobs: {}, procs: null, limits: {}, free: null, error: '',
};

// Claude accounts appear as claude, claude2, claude3…; custom providers come from settings
function provider(key) {
  const custom = S.settings.providers.find((p) => p.id === key);
  if (custom) return { name: custom.name, short: custom.name, logo: custom.logo in LOGOS ? custom.logo : 'huggingface', color: custom.color };
  const claude = /^claude(\d*)$/.exec(key);
  if (claude) {
    const n = claude[1];
    return { name: n ? T`Claude · аккаунт ${n}` : T('Claude · основной'), short: n ? `Claude ${n}` : 'Claude', logo: n ? 'claude2' : 'claude', color: n ? '#e6a04d' : '#d97757' };
  }
  return BUILTIN[key] || { name: key, short: key, logo: 'huggingface', color: '#a78bfa' };
}

// only our own bundled SVG strings are parsed as markup
function svg(markup) {
  const t = document.createElement('template');
  t.innerHTML = markup;
  return t.content;
}

function logo(key) {
  const box = el('span', 'logo', svg(ICONS[key] || LOGOS[provider(key).logo]));
  if (!ICONS[key]) box.title = provider(key).name;
  return box;
}

const accent = (node, key) => { node.style.setProperty('--accent', provider(key).color); return node; };
const pad = (n) => String(n).padStart(2, '0');
const clock = (d) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;
function when(seconds) {
  if (!seconds) return T('неизвестно');
  const d = new Date(seconds * 1000);
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 86400000);
  if (days === 0) return clock(d);
  if (days === 1) return T('вчера ') + clock(d);
  if (days === -1) return T('завтра ') + clock(d);
  return `${pad(d.getDate())}.${pad(d.getMonth() + 1)} ${clock(d)}`;
}
const num = (n) => (typeof n === 'number' ? n.toLocaleString('ru-RU') : T('неизвестно'));
const money = (n) => (typeof n === 'number' ? '$' + n.toFixed(4).replace(/0{1,2}$/, '') : T('неизвестно'));
const tokens = (n) => (n >= 1e6 ? T`${(n / 1e6).toFixed(1)} млн` : n >= 1000 ? T`${Math.round(n / 1000)} тыс.` : String(n));

// percent only when the log names the window or the user set a context threshold
function contextText(s) {
  if (!s.context) return T('контекст неизвестен');
  if (s.window) return T`контекст ${Math.round((100 * s.context) / s.window)}% (${tokens(s.context)} из ${tokens(s.window)})`;
  const max = S.settings.limits[s.provider]?.context;
  return max ? T`контекст ${tokens(s.context)} из вашего порога ${tokens(max)}` : T`контекст ${tokens(s.context)} токенов`;
}

// ---------- rail and list ----------

function railKeys() {
  const has = new Set((S.sessions || []).flatMap((s) => s.groups));
  const keys = [...new Set([...S.found.claude.filter((c) => c !== 'free'), S.found.codex && 'codex', S.found.opencode && 'opencode'].filter(Boolean))];
  for (const key of ['openrouter', 'nvidia', 'free']) if (has.has(key)) keys.push(key);
  for (const p of S.settings.providers) if (!keys.includes(p.id)) keys.push(p.id);
  return keys;
}

function drawRail() {
  const busy = new Set((S.sessions || []).filter((s) => s.state === 'busy').flatMap((s) => s.groups));
  const button = (key, label, on, click) => {
    const b = el('button', 'rail-btn' + (on ? ' on' : ''), logo(key), el('small', '', label), busy.has(key) && el('span', 'rail-live'));
    b.title = ICONS[key] ? label : provider(key).name;
    b.onclick = click;
    return accent(b, key);
  };
  const list = (key) => S.view === 'chats' && S.filter === key;
  const onScreen = panes.filter((p) => !isHub(p.id)).length;
  const open = S.tasks.filter((t) => t.status !== 'done').length;
  $('rail').replaceChildren(
    button('home', T('Обзор'), S.view === 'home', () => show('home')),
    button('hubs', T('Главные'), S.view === 'hubs', () => show('hubs')),
    button('tasks', T`Задачи${open ? ' ' + open : ''}`, S.view === 'tasks', () => show('tasks')),
    button('all', T`Все${onScreen ? ' · ' + onScreen : ''}`, list('all'), () => pick('all')),
    ...railKeys().map((key) => button(key, provider(key).short, list(key), () => pick(key))),
    el('span', 'grow'),
    button('menu', T('Меню'), S.view === 'settings', function (e) { e.stopPropagation(); menu(e.currentTarget); }));
}

// a provider button filters the list; the chats on screen stay
function pick(key) {
  S.filter = key;
  $('list').scrollTop = 0;
  show('chats');
}

function show(view) {
  S.view = view;
  closePopup();
  const section = { home: 'overview', hubs: 'chats' }[view] || view;
  for (const id of ['overview', 'chats', 'tasks', 'settings']) $(id).hidden = id !== section;
  $('side-title').textContent = S.filter === 'all' ? T('Все сессии') : provider(S.filter).short;
  drawRail();
  applyFilter();
  if (view === 'home') drawOverview();
  if (view === 'settings') drawSettings();
  if (view === 'hubs') openHubs();
  if (view === 'chats' || view === 'hubs') layout();
  if (view === 'tasks') drawTasks();
}

function applyFilter() {
  const q = S.query.trim().toLowerCase();
  S.shown = (S.sessions || []).filter((s) =>
    (S.filter === 'all' || s.groups.includes(S.filter)) && (S.subs || !s.subagent) &&
    (!q || `${s.title} ${s.project} ${s.model} ${s.cwd}`.toLowerCase().includes(q)));
  $('side-count').textContent = S.sessions ? S.shown.length : '';
  drawList();
}

// only the rows on screen exist in the DOM
function drawList() {
  const list = $('list');
  const space = $('list-space');
  if (!S.sessions || !S.shown.length) {
    space.style.height = 'auto';
    space.replaceChildren(el('div', 'empty', !S.sessions ? (S.error || T('Читаю сессии…')) : S.query ? T('Ничего не найдено') : T('Сессий нет')));
    return;
  }
  space.style.height = S.shown.length * ROW + 8 + 'px';
  const first = Math.max(0, Math.floor(list.scrollTop / ROW) - 4);
  const last = Math.min(S.shown.length, first + Math.ceil(list.clientHeight / ROW) + 9);
  space.replaceChildren(...S.shown.slice(first, last).map((s, i) => {
    const open = panes.some((p) => p.id === s.id);
    const main = el('button', 'row-main',
      logo(s.groups[0]),
      el('span', 'grow',
        el('div', 'row-title', s.title),
        el('div', 'row-meta', [s.project, VIA[s.via], s.subagent && T('субагент')].filter(Boolean).join(' · ')),
        el('div', 'row-meta', T`${when(s.modified)} · ${s.model || T('модель неизвестна')}`)),
      el('span', 'dot ' + s.state));
    main.title = `${s.title}\n${s.cwd}\n${STATE[s.state]}`;
    main.onclick = (e) => openPane(s, e.ctrlKey);
    const add = el('button', 'row-add', open ? '✓' : '+');
    add.title = open ? T('Уже на экране') : T('Добавить на экран');
    add.onclick = () => openPane(s, true);
    const row = el('div', 'row' + (open ? ' on' : ''), main, add);
    row.style.top = (first + i) * ROW + 4 + 'px';
    return accent(row, s.groups[0]);
  }));
}

async function refreshSessions() {
  try {
    S.sessions = await invoke('sessions');
    S.error = '';
  } catch (e) {
    S.error = T('Не удалось прочитать сессии: ') + e;
  }
  syncPanes();
  drawRail();
  applyFilter();
  if (S.view === 'home') drawOverview();
}
