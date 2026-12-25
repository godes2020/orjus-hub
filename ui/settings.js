'use strict';

const COLORS = { bg: T('Фон'), panel: T('Панели'), card: T('Карточки'), line: T('Границы'), text: T('Текст'), dim: T('Второстепенный текст'), accent: T('Акцент') };
const THEMES = {
  oled: { name: T('OLED (чёрная)'), colors: { bg: '#000000', panel: '#07070a', card: '#0c0c11', line: '#1f1f28', text: '#ececf1', dim: '#85858f', accent: '#a78bfa' } },
  dark: { name: T('Тёмная'), colors: { bg: '#17181c', panel: '#1e2025', card: '#272a31', line: '#353942', text: '#e8e9ee', dim: '#9a9fab', accent: '#8ab4ff' } },
  light: { name: T('Светлая'), colors: { bg: '#f6f6f8', panel: '#ffffff', card: '#eceef2', line: '#d8dbe2', text: '#1b1d23', dim: '#666b77', accent: '#5b47d6' } },
};

const themeById = (id) => THEMES[id] || S.settings.themes.find((t) => t.id === id) || THEMES.oled;
const light = (hex) => [0.3, 0.59, 0.11].reduce((sum, w, i) => sum + w * parseInt(hex.slice(1 + 2 * i, 3 + 2 * i), 16), 0) > 140;

function applyTheme() {
  const colors = { ...THEMES.oled.colors, ...themeById(S.settings.theme).colors };
  const root = document.documentElement;
  for (const [name, value] of Object.entries(colors)) root.style.setProperty(name === 'accent' ? '--all' : '--' + name, value);
  root.style.colorScheme = light(colors.bg) ? 'light' : 'dark';
  root.classList.toggle('light', light(colors.bg));
  root.classList.toggle('sharp', !!S.settings.sharp);
}

async function saveSettings() {
  try {
    S.settings = await invoke('settings_save', { settings: S.settings });
    S.settingsError = '';
  } catch (e) {
    S.settingsError = String(e);
  }
  applyTheme();
}

const field = (label, control, hint) => el('label', 'field', el('span', '', label), control, hint && el('small', 'dim', hint));

function input(type, value, onchange) {
  const i = el('input');
  i.type = type;
  if (type === 'checkbox') i.checked = !!value;
  else i.value = value ?? '';
  if (onchange) i.onchange = () => onchange(type === 'checkbox' ? i.checked : i.value);
  return i;
}

function select(options, value, onchange) {
  const s = el('select', '', ...options.map(([v, label]) => { const o = el('option', '', label); o.value = v; return o; }));
  s.value = value;
  if (onchange) s.onchange = () => onchange(s.value);
  return s;
}

function button(text, click, cls) {
  const b = el('button', cls || 'plain', text);
  b.onclick = click;
  return b;
}

// nothing is deleted or taken off a list without a yes
function ask(title, note, label, run) {
  const dialog = $('dialog');
  dialog.onchange = null;
  dialog.replaceChildren(el('h3', '', title), el('p', 'note', note),
    el('div', 'row-line end', button(T('Отмена'), () => dialog.close()), button(label, () => { dialog.close(); run(); }, 'primary')));
  dialog.showModal();
}

function pluginBlock() {
  const accounts = S.found.claude.filter((c) => c !== 'free');
  if (!accounts.length) return null;
  const block = (key) => {
    const state = S.plugins[key];
    const load = async () => {
      S.plugins[key] = { loading: true };
      drawSettings();
      try { S.plugins[key] = { list: await invoke('plugins', { provider: key }) }; } catch (e) { S.plugins[key] = { error: String(e) }; }
      drawSettings();
    };
    const rows = !state ? [button(T('Показать плагины'), load)]
      : state.loading ? [el('div', 'note', T('Спрашиваю Claude…'))]
      : state.error ? [el('div', 'note bad', state.error), button(T('Повторить'), load)]
      : state.list.length ? state.list.map((plugin) => {
        const box = input('checkbox', plugin.enabled, async (on) => {
          box.disabled = true;
          try { await invoke('plugin_set', { provider: key, id: plugin.id, enabled: on }); } catch (e) { toast(String(e), true); }
          load();
        });
        return el('label', 'prov', box, el('span', 'grow ellipsis', plugin.id), el('span', 'dim', plugin.version || ''));
      }) : [el('div', 'note', T('Плагинов нет'))];
    return el('div', 'plugin-account', el('div', 'limit-name', logo(key), el('b', '', provider(key).name)), ...rows);
  };
  return el('section', 'card', el('h3', '', T('Плагины Claude Code')), el('p', 'note', T('Включение и выключение меняет настройки самого Claude Code. Новые сессии увидят изменение.')), ...accounts.map(block));
}

async function changed() {
  await saveSettings();
  drawSettings();
  drawRail();
}

function themeBlock() {
  const names = [...Object.entries(THEMES).map(([id, t]) => [id, t.name]), ...S.settings.themes.map((t) => [t.id, t.name])];
  const custom = S.settings.themes.find((t) => t.id === S.settings.theme);
  const editor = custom && el('div', 'colors',
    field(T('Название'), input('text', custom.name, (v) => { custom.name = v; changed(); })),
    ...Object.entries(COLORS).map(([key, label]) => {
      const i = input('color', custom.colors[key] || THEMES.oled.colors[key], (v) => { custom.colors[key] = v; changed(); });
      // live preview while the picker is open
      i.oninput = () => { custom.colors[key] = i.value; applyTheme(); };
      return field(label, i);
    }),
    button(T('Удалить тему'), () => ask(T`Удалить тему «${custom.name}»?`, T('Цвета этой темы пропадут.'), T('Удалить'), () => {
      S.settings.themes = S.settings.themes.filter((t) => t.id !== custom.id);
      S.settings.theme = 'oled';
      changed();
    })));
  return el('section', 'card',
    el('h3', '', T('Оформление')),
    field(T('Язык'), select([['en', 'English'], ['ru', 'Русский']], LANG, async (v) => {
      S.settings.lang = v;
      await saveSettings();
      localStorage.setItem('lang', v);
      location.reload();
    })),
    field(T('Тема'), select(names, S.settings.theme || 'oled', (v) => { S.settings.theme = v; changed(); })),
    field(T('Скруглённые углы'), input('checkbox', !S.settings.sharp, (v) => { S.settings.sharp = !v; changed(); })),
    button(T('Создать свою тему из этой'), () => {
      const id = 't' + Date.now().toString(36);
      S.settings.themes.push({ id, name: T`Моя тема ${S.settings.themes.length + 1}`, colors: { ...themeById(S.settings.theme).colors } });
      S.settings.theme = id;
      changed();
    }),
    editor);
}

function limitBlock() {
  const rows = canStart().map((key) => {
    const t = S.settings.limits[key] || {};
    const set = (name, value) => {
      const n = Math.floor(Number(value));
      S.settings.limits[key] = { ...t, [name]: n > 0 ? (name === 'context' ? n : Math.min(100, n)) : null };
      changed();
    };
    const percent = (name, label) => {
      const i = input('number', t[name], (v) => set(name, v));
      i.min = 1;
      i.max = 100;
      i.placeholder = T('нет');
      i.disabled = !hasLimits(key);
      return field(label, i, !hasLimits(key) ? T('провайдер не сообщает') : t[name] ? T`останется не меньше ${100 - t[name]}%` : '');
    };
    const ctx = input('number', t.context, (v) => set('context', v));
    ctx.min = 1;
    ctx.step = 1000;
    ctx.placeholder = T('нет');
    return accent(el('div', 'limit-row', el('span', 'limit-name', logo(key), el('b', '', provider(key).short)),
      percent('session', T('Лимит 5 часов, не больше %')), percent('week', T('Недельный, не больше %')), field(T('Контекст, не больше токенов'), ctx)), key);
  });
  return el('section', 'card',
    el('h3', '', T('Мои пороги')),
    el('p', 'note', T('Когда порог достигнут, приложение не отправляет сообщения и не создаёт сессии этого провайдера. Пример: в Codex оставить не меньше 25% — впишите 75. Если порог задан, а остаток узнать не удалось, отправка тоже останавливается. Пороги действуют только внутри Orjus Hub.')),
    ...rows);
}

function providerBlock() {
  const draft = S.draftProvider ||= { name: '', logo: 'qwen', color: '#a78bfa', kind: 'model', value: '' };
  const hints = { model: T('часть названия модели, например qwen'), codex: T('полный путь к папке Codex (внутри неё sessions)') };
  const preview = el('span', 'logo', svg(LOGOS[draft.logo]));
  const value = input('text', draft.value, (v) => { draft.value = v; });
  value.placeholder = hints[draft.kind];
  return el('section', 'card',
    el('h3', '', T('Провайдеры')),
    ...S.settings.providers.filter((p) => p.kind !== 'claude').map((p) => accent(el('div', 'prov', logo(p.id), el('span', 'grow ellipsis', `${p.name}: ${p.value}`),
      button(T('Удалить'), () => ask(T`Удалить провайдера «${p.name}»?`, T('Чаты останутся на диске.'), T('Удалить'), () => { S.settings.providers = S.settings.providers.filter((x) => x.id !== p.id); S.filter = 'all'; changed().then(refreshSessions); }))), p.id)),
    field(T('Название'), input('text', draft.name, (v) => { draft.name = v; })),
    field(T('Логотип'), el('span', 'row-line', preview, select(Object.keys(LOGOS).map((k) => [k, k]), draft.logo, (v) => { draft.logo = v; drawSettings(); }))),
    field(T('Цвет'), input('color', draft.color, (v) => { draft.color = v; })),
    field(T('Откуда брать сессии'), select([['model', T('Отбор по названию модели')], ['codex', T('Ещё одна папка Codex')]], draft.kind, (v) => { draft.kind = v; drawSettings(); })),
    field(T('Значение'), value),
    button(T('Добавить провайдера'), () => {
      draft.value = value.value.trim();
      if (!draft.name.trim() || !draft.value) {
        S.settingsError = T('Впишите название и значение');
        return drawSettings();
      }
      S.settings.providers.push({ ...draft, id: 'p' + Date.now().toString(36) });
      S.draftProvider = null;
      changed().then(refreshSessions);
    }, 'primary'));
}

function hubBlock() {
  if (!S.settings.hubs.length) return null;
  return el('section', 'card', el('h3', '', T('Главные чаты')),
    el('p', 'note', T('Без «запускать самому» каждое поручение ждёт вашего нажатия. С ним главный чат сам тратит лимиты других провайдеров (не больше 20 запусков за один запуск программы).')),
    ...S.settings.hubs.map((hub) => el('div', 'prov', el('span', 'grow ellipsis', hub.name),
      el('label', 'prov-check', input('checkbox', hub.auto, (v) => { hub.auto = v; changed(); }), T(' запускать самому')),
      el('label', 'prov-check', input('checkbox', hub.write, (v) => { hub.write = v; changed(); }), T(' помощникам менять файлы')),
      button(T('Убрать из главных'), () => ask(T`Убрать «${hub.name}» из главных?`, T('Сам чат и его история останутся.'), T('Убрать'), () => { S.settings.hubs = S.settings.hubs.filter((h) => h.session !== hub.session); changed(); })))));
}

function drawSettings() {
  const box = $('settings');
  const top = box.scrollTop;
  box.replaceChildren(...[el('h2', '', T('Настройки')),
    S.settingsError && el('p', 'bad', S.settingsError),
    themeBlock(), accountBlock(), foundBlock(), limitBlock(), providerBlock(), hubBlock(), pluginBlock(),
    el('p', 'note', T('Настройки лежат в файле .orjushub\\settings.json в вашей папке пользователя. Там же история лимитов limits.jsonl.'))].filter(Boolean));
  box.scrollTop = top;
}

// ---------- new session ----------

const pending = { job: '', hub: '' };

// every new session goes through here: the dialog, a moved chat, an orchestrator
async function startSession(options, extra = {}) {
  const files = [];
  for (const f of options.files) files.push(await invoke('attach_save', { name: f.name, data: f.data.slice(f.data.indexOf(',') + 1) }));
  pending.job = await invoke('create', { ...options, files });
  pending.hub = extra.hub || '';
  pending.task = extra.task || '';
  S.jobs[pending.job] = { running: true, error: '', session: '' };
  show(extra.hub ? 'hubs' : 'chats');
  toast(T('Создаю сессию…'));
}

const folderList = () => [...new Set((S.sessions || []).map((s) => s.cwd).filter(Boolean))].slice(0, 40);

function newSession(task) {
  const target = targetPicker(S.filter);
  const cwd = input('text', S.sessions?.find((s) => s.cwd)?.cwd || '');
  suggest(cwd, folderList());
  cwd.placeholder = T('C:\\путь\\к\\проекту');
  const text = el('textarea');
  text.rows = 4;
  text.placeholder = T('Первое сообщение');
  if (task?.id) text.value = `${task.title}\n\n${task.note}`.trim();
  const picker = el('input');
  picker.type = 'file';
  picker.multiple = true;
  picker.hidden = true;
  const holder = { files: [], previews: el('div', 'previews') };
  picker.onchange = () => { addFiles(holder, picker.files); picker.value = ''; };
  const write = input('checkbox', false);
  const error = el('p', 'bad');
  const dialog = $('dialog');
  const go = button(T('Создать'), async () => {
    go.disabled = true;
    error.textContent = '';
    try {
      await startSession({ ...target.value(), cwd: cwd.value, text: text.value, write: write.checked, files: holder.files }, { task: task?.id });
      dialog.close();
    } catch (e) {
      error.textContent = String(e);
      go.disabled = false;
    }
  }, 'primary');
  const signin = el('div');
  const showSignin = () => signin.replaceChildren(...[signinNote(target.value().provider)].filter(Boolean));
  dialog.onchange = showSignin;
  showSignin();
  dialog.replaceChildren(el('h3', '', T('Новая сессия')), ...target.nodes, signin, field(T('Папка проекта'), cwd), field(T('Сообщение'), text), field(T('Файлы'), el('span', 'row-line', button(T('Выбрать файлы'), () => picker.click()), picker)), holder.previews,
    field(T('Разрешить менять файлы'), write), error, el('div', 'row-line end', button(T('Отмена'), () => dialog.close()), go));
  dialog.showModal();
}

function toast(message, bad) {
  document.querySelector('.toast')?.remove();
  const node = el('div', 'toast' + (bad ? ' bad' : ''), message);
  document.body.append(node);
  setTimeout(() => node.remove(), bad ? 12000 : 4000);
}

// the new session appears on disk a moment after the program names it
async function pendingSession() {
  if (!pending.job) return;
  const job = S.jobs[pending.job];
  if (job?.session) {
    await refreshSessions();
    const s = jobSession(job.session);
    if (s) {
      const key = pending.job;
      pending.job = '';
      if (pending.hub) {
        S.settings.hubs.push({ session: s.id, name: pending.hub, auto: false, write: false, done: [] });
        await saveSettings();
      }
      if (pending.task) await taskOps([{ op: 'update', id: pending.task, status: 'progress', session: s.id, provider: s.provider }]);
      openPane(s, true);
      panes.find((p) => p.id === s.id).job = key;
      return;
    }
  }
  if (!job?.running) {
    toast(job?.error || T('Программа закончила работу, а сессия не появилась'), true);
    pending.job = '';
  }
}
