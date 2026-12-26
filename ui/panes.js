'use strict';

// chats on screen: each pane reads and writes its own session
const panes = [];
const MAX_PANES = 12;
let active = null;
let dragged = null;

const TOOLS = { Bash: T('Команда'), PowerShell: T('Команда'), shell: T('Команда'), exec_command: T('Команда'), Read: T('Чтение файла'), Write: T('Запись файла'), Edit: T('Правка файла'), MultiEdit: T('Правка файла'), apply_patch: T('Правка файла'), Grep: T('Поиск в файлах'), Glob: T('Поиск файлов'), WebSearch: T('Поиск в интернете'), WebFetch: T('Страница из интернета'), Agent: T('Субагент'), TodoWrite: T('Список задач'), bash: T('Команда'), read: T('Чтение файла'), write: T('Запись файла'), edit: T('Правка файла'), grep: T('Поиск в файлах'), glob: T('Поиск файлов') };
const EFFORTS = { minimal: T('минимальное'), low: T('низкое'), medium: T('среднее'), high: T('высокое'), xhigh: T('очень высокое'), max: T('максимум'), ultra: T('ультра'), persistent: T('настойчивое') };
const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

function messageNode(m, fresh, p) {
  const cls = fresh ? ' fresh' : '';
  if (m.role === 'note') return el('div', 'm note' + cls, m.text);
  if (m.role === 'tool' || m.role === 'result' || m.role === 'thinking') {
    const summary = el('summary', m.name === T('Ошибка') ? 'bad' : '', el('b', '', TOOLS[m.name] || m.name || T('Инструмент')), m.text.replace(/\s+/g, ' ').slice(0, 160));
    const details = el('details', '', summary);
    // the body is built on first open
    details.addEventListener('toggle', () => details.append(el('pre', '', m.text || T('(пусто)'))), { once: true });
    return el('div', 'm fold' + cls, details);
  }
  const time = m.ts ? when(Date.parse(m.ts) / 1000) : '';
  const who = m.role === 'user'
    ? el('div', 'who', [T('Запрос'), time].filter(Boolean).join(' · '))
    : el('div', 'who', modelLogo(m.model, p?.session.groups[0]), [modelName(m.model) || T('Ответ'), time].filter(Boolean).join(' · '));
  return el('div', `m ${m.role}${cls}`, who, markdown(m.text), m.role === 'assistant' && p && hubActions(p, m));
}

const nearBottom = (p) => p.scroll.scrollHeight - p.scroll.scrollTop - p.scroll.clientHeight < 120;
const toBottom = (p) => { p.scroll.scrollTop = p.scroll.scrollHeight; };

function remember() {
  localStorage.setItem('panes', JSON.stringify(panes.map((p) => ({ id: p.id, w: p.w, h: p.h }))));
}

function iconButton(name, title, click, cls) {
  const b = el('button', 'icon' + (cls ? ' ' + cls : ''), icon(name));
  b.title = title;
  b.setAttribute('aria-label', title);
  b.onclick = click;
  return b;
}

// on a narrow chat only the pencil is left of the words
function writeLabel(p) {
  const label = el('label', 'dim write', p.write, icon('edit'), el('span', 'label', T(' менять файлы')));
  label.title = T('Разрешить менять файлы');
  return label;
}

function createPane(s) {
  const p = { id: s.id, session: s, start: 0, end: 0, busy: true, job: '', error: '', big: false, files: [], tools: [], tune: { model: '', effort: '' }, w: 0, h: 0, side: false };
  p.logo = el('span', 'logo');
  p.title = el('b', 'ellipsis');
  p.sub = el('small', 'dim ellipsis');
  p.dot = el('span', 'dot');
  p.head = el('header', 'pane-head', p.dot, p.logo, el('span', 'grow titles', p.title, p.sub),
    iconButton('side', T('Боковая панель'), () => { p.side = !p.side; drawSide(p); }),
    iconButton('move', T('Перенести на другую модель или провайдера'), () => transferDialog(p)),
    iconButton('grow', T('Развернуть или свернуть'), () => { p.big = !p.big; layout(); }),
    iconButton('close', T('Убрать с экрана'), () => closePane(p)));
  p.head.draggable = true;
  p.head.addEventListener('dragstart', (e) => { dragged = p; e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/plain', p.id); });
  p.head.addEventListener('dragend', () => { dragged = null; });

  p.messages = el('div', 'messages', el('div', 'empty', T('Открываю…')));
  p.older = el('button', 'older', T('Показать раньше'));
  p.older.hidden = true;
  p.older.onclick = () => loadOlder(p);
  p.scroll = el('div', 'scroll', p.older, p.messages);

  p.note = el('p', 'send-note');
  p.previews = el('div', 'previews');
  p.input = el('textarea');
  p.input.rows = 1;
  p.input.placeholder = T('Сообщение… Enter отправляет');
  p.input.addEventListener('input', () => grown(p.input));
  p.input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      sendMessage(p);
    }
  });
  p.input.addEventListener('paste', (e) => {
    if (e.clipboardData.files.length) {
      e.preventDefault();
      addFiles(p, e.clipboardData.files);
    }
  });
  const picker = el('input');
  picker.type = 'file';
  picker.multiple = true;
  picker.hidden = true;
  picker.onchange = () => { addFiles(p, picker.files); picker.value = ''; };
  p.attach = iconButton('plus', T('Прикрепить файл, картинку, видео или аудио'), () => picker.click(), 'round');
  p.sendButton = el('button', 'send', icon('send'));
  p.sendButton.onclick = () => (S.jobs[p.job]?.running ? invoke('stop', { id: p.job }) : sendMessage(p));

  p.write = el('input');
  p.write.type = 'checkbox';
  p.providerSelect = el('select', 'mini');
  p.providerSelect.title = T('Провайдер');
  p.providerSelect.iconFor = (key) => logo(key);
  // another provider means a new session with this history, so it is confirmed in a dialog first
  p.providerSelect.onchange = () => {
    const to = p.providerSelect.value;
    p.providerSelect.value = p.session.provider;
    transferDialog(p, to);
  };
  p.providerLogo = el('span', 'logo');
  p.modelLogo = el('span', 'logo');
  p.modelSelect = el('select', 'mini');
  p.modelSelect.iconFor = (id) => modelLogo(id || p.session.model, p.session.provider);
  p.modelSelect.title = T('Модель');
  p.modelSelect.onchange = () => { p.tune.model = p.modelSelect.value; p.tune.effort = ''; drawTune(p); };
  p.effortSelect = el('select', 'mini');
  p.effortSelect.title = T('Уровень размышления');
  p.effortSelect.onchange = () => { p.tune.effort = p.effortSelect.value; };
  p.folder = el('button', 'chip');
  p.folder.onclick = () => invoke('open_folder', { id: p.id }).catch((e) => toast(String(e), true));
  p.contextRing = el('button', 'ring');
  p.contextRing.onclick = (e) => { e.stopPropagation(); popup(p.contextRing, contextPopup(p)); };
  p.limitRing = el('button', 'ring');
  p.limitRing.onclick = (e) => { e.stopPropagation(); popup(p.limitRing, limitPopup(p.session.provider)); };

  p.body = el('div', 'pane-body', el('div', 'pane-chat',
    p.scroll,
    el('footer', 'composer', p.note, p.previews,
      el('div', 'send-row', p.attach, p.input, p.sendButton, picker),
      el('div', 'tools-row', p.folder, writeLabel(p), el('span', 'grow'), el('span', 'pick', p.providerLogo, p.providerSelect), el('span', 'pick', p.modelLogo, p.modelSelect), p.effortSelect, p.contextRing, p.limitRing))));
  p.sidePanel = el('aside', 'pane-side');
  p.sidePanel.hidden = true;
  p.body.append(p.sidePanel);

  const handle = el('span', 'resize');
  handle.title = T('Тяните, чтобы изменить размер. Двойной щелчок вернёт обычный.');
  handle.addEventListener('pointerdown', (e) => resizeStart(p, e));
  handle.addEventListener('dblclick', () => { p.w = 0; p.h = 0; sizePane(p); remember(); });

  p.node = el('article', 'pane', p.head, p.body, handle);
  p.node.addEventListener('pointerdown', () => focusPane(p));
  p.node.addEventListener('focusin', () => focusPane(p));
  p.node.addEventListener('dragover', (e) => {
    if ((dragged && dragged !== p) || e.dataTransfer.types.includes('Files')) {
      e.preventDefault();
      p.node.classList.add('drop');
    }
  });
  p.node.addEventListener('dragleave', (e) => { if (!p.node.contains(e.relatedTarget)) p.node.classList.remove('drop'); });
  p.node.addEventListener('drop', (e) => {
    p.node.classList.remove('drop');
    e.preventDefault();
    if (e.dataTransfer.files.length) return addFiles(p, e.dataTransfer.files);
    if (!dragged || dragged === p) return;
    panes.splice(panes.indexOf(dragged), 1);
    panes.splice(panes.indexOf(p) + (e.offsetX > p.node.clientWidth / 2 ? 1 : 0), 0, dragged);
    remember();
    layout();
  });
  if (!calm()) p.node.animate([{ opacity: 0, transform: 'scale(.92) translateY(14px)' }, { opacity: 1, transform: 'none' }], { duration: 320, easing: 'cubic-bezier(.2,.8,.2,1)' });
  drawPane(p);
  return p;
}

function sizePane(p) {
  p.node.style.flex = p.w ? `0 0 ${p.w}px` : '';
  p.node.style.height = p.h ? `${p.h}px` : '';
}

function resizeStart(p, event) {
  event.preventDefault();
  const from = { x: event.clientX, y: event.clientY, w: p.node.offsetWidth, h: p.node.offsetHeight };
  const move = (e) => {
    p.w = Math.max(280, Math.min($('grid').clientWidth - 16, from.w + e.clientX - from.x));
    p.h = Math.max(240, from.h + e.clientY - from.y);
    sizePane(p);
  };
  const stop = () => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', stop);
    remember();
  };
  addEventListener('pointermove', move);
  addEventListener('pointerup', stop);
}

function focusPane(p) {
  active = p;
  for (const x of panes) x.node.classList.toggle('active', x === p);
}

function grown(box) {
  box.style.height = 'auto';
  box.style.height = Math.min(120, box.scrollHeight + 2) + 'px';
}

// ---------- attachments ----------

function addFiles(p, list) {
  for (const file of list) {
    if (p.files.length >= 10) return toast(T('Не больше 10 файлов за раз'), true);
    if (file.size > 25 * 1024 * 1024) { toast(T`${file.name}: больше 25 МБ`, true); continue; }
    const item = { name: file.name || T('вставка.png'), type: file.type, data: '' };
    const reader = new FileReader();
    reader.onload = () => { item.data = reader.result; p.files.push(item); drawFiles(p); };
    reader.readAsDataURL(file);
  }
}

function preview(item) {
  const kind = item.type.split('/')[0];
  if (kind === 'image') { const i = el('img'); i.src = item.data; i.alt = item.name; return i; }
  if (kind === 'video' || kind === 'audio') { const v = el(kind); v.src = item.data; v.controls = true; return v; }
  return el('span', 'file-icon', '📄');
}

function drawFiles(p) {
  p.previews.replaceChildren(...p.files.map((item, i) => {
    const box = el('figure', 'preview', preview(item), el('figcaption', 'ellipsis', item.name),
      iconButton('close', T('Убрать'), () => { p.files.splice(i, 1); drawFiles(p); }, 'remove'));
    box.title = item.name;
    return box;
  }));
}

// ---------- screen ----------

// click opens in place of the current chat, "+" puts one more on screen
function openPane(s, add) {
  let p = panes.find((x) => x.id === s.id);
  if (!p) {
    p = createPane(s);
    const at = add || (active && isHub(active.id)) ? -1 : panes.indexOf(active);
    if (at >= 0) panes.splice(at, 1, p);
    else if (panes.length < MAX_PANES) panes.push(p);
    else panes[panes.length - 1] = p;
    loadChat(p);
  }
  if (!add) for (const x of panes) x.big = false;
  focusPane(p);
  remember();
  const view = isHub(p.id) ? 'hubs' : 'chats';
  if (S.view === view) { layout(); drawRail(); drawList(); } else show(view);
}

// the lead view shows every lead chat, also one that was never opened from the list
function openHubs() {
  for (const hub of S.settings.hubs) {
    const s = S.sessions?.find((x) => x.id === hub.session);
    if (!s || panes.length >= MAX_PANES || panes.some((x) => x.id === s.id)) continue;
    const p = createPane(s);
    panes.push(p);
    loadChat(p);
  }
}

function closePane(p) {
  const drop = () => {
    const at = panes.indexOf(p);
    if (at < 0) return;
    panes.splice(at, 1);
    if (active === p) active = panes[panes.length - 1] || null;
    remember();
    layout();
    drawRail();
    drawList();
  };
  if (calm()) return drop();
  p.node.animate([{ opacity: 1 }, { opacity: 0, transform: 'scale(.9)' }], { duration: 160, easing: 'ease-in' }).onfinish = drop;
}

// rows fill the screen; a shorter last row stretches its chats
function layout() {
  const grid = $('grid');
  if (S.view !== 'chats' && S.view !== 'hubs') return;
  const mine = panes.filter((p) => isHub(p.id) === (S.view === 'hubs'));
  const big = mine.find((p) => p.big);
  const shown = big ? [big] : mine;
  const n = shown.length;
  const columns = n <= 1 ? 1 : n <= 4 ? 2 : n <= 6 ? 3 : 4;
  grid.style.setProperty('--columns', columns);
  grid.style.setProperty('--rows', Math.max(1, Math.ceil(n / columns)));
  const nodes = shown.map((p) => p.node);
  if (!n) nodes.push(el('div', 'empty grow', S.view === 'hubs'
    ? T('Главный чат раздаёт задачи другим провайдерам. Нажмите «+ Главный чат».')
    : T('Выберите сессию в списке слева. Кнопка «+» добавляет ещё один чат на экран, можно до 12.')));
  // moving a node loses its scroll position, so touch the grid only when it changed
  if (nodes.length !== grid.children.length || nodes.some((x, i) => grid.children[i] !== x)) {
    const tops = shown.map((p) => [p, p.scroll.scrollTop, nearBottom(p)]);
    const before = new Map(shown.filter((p) => p.node.isConnected).map((p) => [p, p.node.getBoundingClientRect()]));
    grid.replaceChildren(...nodes);
    for (const p of shown) sizePane(p);
    for (const [p, top, stick] of tops) stick ? toBottom(p) : (p.scroll.scrollTop = top);
    // chats glide to their new places
    if (!calm()) for (const [p, old] of before) {
      const now = p.node.getBoundingClientRect();
      if (old.left !== now.left || old.top !== now.top) p.node.animate([{ transform: `translate(${old.left - now.left}px, ${old.top - now.top}px)` }, { transform: 'none' }], { duration: 300, easing: 'cubic-bezier(.2,.8,.2,1)' });
    }
  } else for (const p of shown) sizePane(p);
  for (const p of shown) if (big) p.node.style.cssText += 'flex:1 0 100%;height:100%';
  $('bar-count').textContent = n ? (S.view === 'hubs' ? T`Главных чатов на экране: ${mine.length}` : T`Чатов на экране: ${mine.length}`) : '';
  $('bar-hint').hidden = S.view === 'hubs';
  $('new-hub').hidden = S.view !== 'hubs';
}

// ---------- state ----------

const heldElsewhere = (p) => {
  const s = p.session;
  const ours = p.job && S.jobs[p.job] && !S.jobs[p.job].running;
  return s.live || (s.state !== 'done' && !ours);
};

function drawTune(p) {
  const list = modelsFor(p.session.provider);
  const options = (node, pairs, value) => {
    const key = JSON.stringify([pairs, value]);
    if (node.dataset.key === key) return;
    node.dataset.key = key;
    node.replaceChildren(...pairs.map(([v, label, info]) => { const o = el('option', '', label); o.value = v; if (info) o.dataset.info = info; return o; }));
    node.value = value;
  };
  const own = p.session.provider;
  const keys = canStart();
  options(p.providerSelect, (keys.includes(own) ? keys : [own, ...keys]).map((k) => [k, provider(k).name]), own);
  options(p.modelSelect, [['', modelName(p.session.model) || T('Модель как была'), modelInfo(list.find((m) => m.id === p.session.model))], ...list.filter((m) => m.id !== p.session.model).map((m) => [m.id, modelName(m.id), modelInfo(m)])], p.tune.model);
  const chosen = list.find((m) => m.id === (p.tune.model || p.session.model));
  const efforts = chosen?.efforts || [...new Set(list.flatMap((m) => m.efforts))];
  options(p.effortSelect, [['', T('Размышление: как было')], ...efforts.map((e) => [e, T`Размышление: ${EFFORTS[e] || e}`])], p.tune.effort);
  p.modelSelect.hidden = !list.length;
  p.modelLogo.parentElement.hidden = !list.length;
  const shown = `${own} ${chosen?.id || p.session.model}`;
  if (p.modelLogo.dataset.key !== shown) {
    p.modelLogo.dataset.key = shown;
    p.providerLogo.replaceChildren(...logo(own).childNodes);
    p.modelLogo.replaceChildren(...modelLogo(chosen?.id || p.session.model, own).childNodes);
  }
  p.effortSelect.hidden = !efforts.length;
}

function drawRings(p) {
  const s = p.session;
  const limit = s.window || S.settings.limits[s.provider]?.context;
  const used = limit && s.context ? Math.min(100, Math.round((100 * s.context) / limit)) : 0;
  p.contextRing.style.setProperty('--p', used);
  p.contextRing.title = contextText(s);
  p.contextRing.classList.toggle('full', used >= 85);
  const top = topLimit(s.provider);
    p.limitRing.style.setProperty('--p', top ? Math.round(top.used_percent) : 0);
  const spent = S.usage?.[s.provider];
  p.limitRing.title = top ? T`${top.name}: занято ${Math.round(top.used_percent)}%`
    : spent ? T`Расход за 5 часов: ${tokens(spent.h5.new)}, за 7 дней: ${tokens(spent.week.new)}` : T('Лимиты неизвестны');
  p.limitRing.classList.toggle('full', !!top && top.used_percent >= 85);
}

function drawSide(p) {
  p.sidePanel.hidden = !p.side;
  if (!p.side) return;
  const s = p.session;
  const files = [...new Set(p.tools.flatMap((t) => {
    try {
      const v = JSON.parse(t.text);
      return [v.file_path, v.path, v.filename].filter((x) => typeof x === 'string' && /\.\w{1,8}$/.test(x));
    } catch (_) { return []; }
  }))].slice(-30).reverse();
  const row = (label, value) => el('div', 'kv', el('span', '', label), el('span', '', value));
  const folder = el('button', 'plain', T('Открыть папку'));
  folder.onclick = p.folder.onclick;
  p.sidePanel.replaceChildren(
    el('h4', '', T('Среда')),
    row(T('Где'), T('этот компьютер')),
    el('div', 'note', s.cwd || T('папка неизвестна')),
    folder,
    row(T('Провайдер'), provider(s.groups[0]).name),
    row(T('Запущена из'), VIA[s.via] || T('неизвестно')),
    row(T('Модель'), modelName(s.model) || T('неизвестна')),
    row(T('Контекст'), s.context ? tokens(s.context) : T('неизвестно')),
    el('h4', '', T('Файлы в работе')),
    ...(files.length ? files.map((f) => { const d = el('div', 'side-file ellipsis', '📄 ' + f.split(/[\\/]/).pop()); d.title = f; return d; }) : [el('div', 'note', T('Пока не было'))]));
}

function drawPane(p) {
  const s = p.session;
  accent(p.node, s.groups[0]);
  const key = `${s.groups[0]} ${s.model}`;
  if (p.logo.dataset.key !== key) {
    p.logo.dataset.key = key;
    p.logo.replaceChildren(modelLogo(s.model, s.groups[0]));
  }
  const hub = S.settings.hubs.find((h) => h.session === p.id);
  p.title.textContent = hub ? `★ ${hub.name}` : s.title;
  p.sub.textContent = [contextText(s), modelName(s.model), provider(s.groups[0]).short, VIA[s.via]].filter(Boolean).join(' · ');
  p.head.title = T`${s.title}\n${s.project}\n${s.cwd}\n${STATE[s.state]} · изменена ${when(s.modified)}`;
  p.dot.className = 'dot ' + s.state;
  p.folder.replaceChildren(icon('folder'), el('span', 'label', s.project || T('папка')));
  p.folder.title = s.cwd;

  const job = S.jobs[p.job];
  const running = !!job?.running;
  const single = p.session.provider === 'codex' || s.provider === 'opencode';
  const blocked = s.id.includes(':log:') ? T('Разовый запуск без сохранённой сессии: продолжить нельзя.')
    : s.subagent ? T('Субагенту написать нельзя.')
    : single && heldElsewhere(p) && !running ? T('Программа сейчас работает в этой сессии. Дождитесь конца.') : '';
  const error = p.error || job?.error || '';
  p.note.textContent = blocked || error || (running ? T('Отвечает…') : '')
    || (!single && heldElsewhere(p) ? T('Открыта в другой программе: сообщение уйдёт в копию с той же историей.') : '');
  p.note.className = 'send-note ' + (error && !blocked ? 'bad' : 'dim');
  const signin = !blocked && !p.note.textContent && signinNote(s.provider);
  if (signin) p.note.append(signin);
  p.node.classList.toggle('answering', running || s.state === 'busy');
  p.input.disabled = !!blocked;
  p.attach.disabled = !!blocked;
  p.sendButton.disabled = !!blocked && !running;
  if (p.sendButton.dataset.glyph !== String(running)) {
    p.sendButton.dataset.glyph = String(running);
    p.sendButton.replaceChildren(icon(running ? 'stop' : 'send'));
  }
  p.sendButton.title = running ? T('Остановить') : T('Отправить');
  p.sendButton.classList.toggle('stop', running);
  drawTune(p);
  drawRings(p);
}

function syncPanes() {
  for (const p of panes) {
    const fresh = S.sessions?.find((s) => s.id === p.id);
    if (fresh) p.session = fresh;
    drawPane(p);
    if (p.side) drawSide(p);
  }
}

function addMessages(p, messages, fresh) {
  p.tools.push(...messages.filter((m) => m.role === 'tool'));
  return messages.map((m) => messageNode(m, fresh, p));
}

async function loadChat(p) {
  p.busy = true;
  p.tools = [];
  const id = p.id;
  try {
    let page = await invoke('chat', { id, before: null, after: null });
    p.end = page.end;
    p.start = page.start;
    let messages = page.messages;
    // the last block of a log may hold only service rows
    for (let i = 0; i < 6 && messages.length < 30 && p.start > 0; i++) {
      page = await invoke('chat', { id, before: p.start, after: null });
      p.start = page.start;
      messages = page.messages.concat(messages);
    }
    p.messages.replaceChildren(...(messages.length ? addMessages(p, messages, false) : [el('div', 'empty', T('Сообщений нет'))]));
    p.older.hidden = p.start === 0;
    requestAnimationFrame(() => { toBottom(p); requestAnimationFrame(() => toBottom(p)); });
  } catch (e) {
    p.messages.replaceChildren(el('div', 'empty', String(e)));
  } finally {
    p.busy = false;
  }
}

async function loadOlder(p) {
  if (p.busy || !p.start) return;
  p.busy = true;
  p.older.textContent = T('Читаю…');
  try {
    const page = await invoke('chat', { id: p.id, before: p.start, after: null });
    p.start = page.start;
    const anchor = p.messages.firstElementChild;
    const was = anchor?.getBoundingClientRect().top;
    p.messages.prepend(...page.messages.map((m) => messageNode(m, false)));
    if (anchor) p.scroll.scrollTop += anchor.getBoundingClientRect().top - was;
  } finally {
    p.busy = false;
    p.older.textContent = T('Показать раньше');
    p.older.hidden = p.start === 0;
  }
}

async function follow() {
  if (S.view !== 'chats' && S.view !== 'hubs') return;
  await Promise.all(panes.map(async (p) => {
    if (p.busy) return;
    p.busy = true;
    try {
      const page = await invoke('chat', { id: p.id, before: null, after: p.end });
      p.end = page.end;
      if (!page.messages.length) return;
      const stick = nearBottom(p);
      const box = p.messages;
      if (page.reset) {
        p.tools = [];
        box.replaceChildren(...addMessages(p, page.messages, false));
      } else {
        box.querySelector('.empty')?.remove();
        box.append(...addMessages(p, page.messages, true));
      }
      // keep the page light during very long live sessions
      if (stick && box.children.length > 600) {
        while (box.children.length > 400) box.firstElementChild.remove();
        p.older.hidden = true;
      }
      if (stick) toBottom(p);
    } catch (_) { /* the file may be replaced mid-read; next tick retries */ } finally {
      p.busy = false;
    }
  }));
}

async function sendMessage(p, preset) {
  const text = (preset || p.input.value).trim() || (p.files.length ? T('Посмотри прикреплённые файлы.') : '');
  if (!text || p.input.disabled || S.jobs[p.job]?.running || p.sending) return;
  p.sending = true;
  p.error = '';
  try {
    const files = [];
    if (!preset) for (const f of p.files) files.push(await invoke('attach_save', { name: f.name, data: f.data.slice(f.data.indexOf(',') + 1) }));
    p.job = await invoke('send', { id: p.id, text, write: p.write.checked, model: p.tune.model, effort: p.tune.effort, files });
    S.jobs[p.job] = { running: true, error: '', session: p.job };
    if (!preset) {
      p.input.value = '';
      p.files = [];
      drawFiles(p);
      grown(p.input);
    }
  } catch (e) {
    p.error = String(e);
  }
  p.sending = false;
  drawPane(p);
}

// the session a job writes into: an exact id, or one ending in the id the program announced
const jobSession = (id) => {
  if (!id) return null;
  const tail = id.split(':').pop();
  return S.sessions?.find((s) => s.id === id || (id.includes(':new:') && s.id.endsWith(tail)));
};

async function pollJobs() {
  const starting = panes.some((p) => p.job && !jobSession(S.jobs[p.job]?.session)) || pending.job || helpers.length;
  if (!Object.values(S.jobs).some((j) => j.running) && !starting) return;
  S.jobs = await invoke('jobs');
  await pendingSession();
  await pollHelpers();
  for (const p of panes) {
    const target = S.jobs[p.job]?.session;
    // the answer goes into a copy: show the copy instead
    if (target && target !== p.id && !target.includes(':new:')) {
      await refreshSessions();
      const copy = jobSession(target);
      if (copy) {
        renameHub(p.id, copy.id);
        p.id = copy.id;
        p.session = copy;
        remember();
        loadChat(p);
      }
    }
    drawPane(p);
  }
}
