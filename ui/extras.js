'use strict';

// ---------- models and their logos ----------

const MAKERS = [
  [/claude|opus|sonnet|haiku|fable/i, 'claude', 'Claude'],
  [/gpt|^o\d|astra|codex/i, 'openai', 'OpenAI'],
  [/qwen/i, 'qwen'], [/deepseek/i, 'deepseek'], [/gemini|gemma/i, 'gemini'], [/mistral|mixtral|devstral/i, 'mistral'],
  [/llama|^meta|muse/i, 'meta'], [/kimi|moonshot/i, 'kimi'], [/grok/i, 'grok'], [/glm|zhipu/i, 'zhipu'], [/minimax/i, 'minimax'],
  [/cohere|command-/i, 'cohere'], [/nemotron|nvidia/i, 'nvidia'],
];

const makerOf = (model) => MAKERS.find(([pattern]) => pattern.test(model || ''));

function modelLogo(model, fallback) {
  const maker = makerOf(model);
  const key = maker ? maker[1] : provider(fallback || 'free').logo;
  const box = el('span', 'logo', svg(LOGOS[key]));
  box.title = model || '';
  return box;
}

// "nvidia/nemotron-3-super:free" reads as "nemotron 3 super", "claude-opus-5-6" as "Claude Opus 5.6"
function modelName(model) {
  if (!model) return '';
  const known = Object.values(S.models).flat().find((m) => m.id === model || m.id === model.split('#')[0]);
  if (known?.name && known.name !== known.id) return known.name;
  const short = model.split('#')[0].split('/').pop().replace(/:free$|-free$/, '').replace(/-\d{8}$/, '');
  const claude = /^(?:claude-)?(opus|sonnet|haiku|fable)-?([\d-]*)/i.exec(short);
  if (claude) return `Claude ${claude[1][0].toUpperCase()}${claude[1].slice(1)}${claude[2] ? ' ' + claude[2].replace(/-/g, '.') : ''}`;
  if (/^gpt/i.test(short)) return short.replace(/^gpt/i, 'GPT').replace(/-([a-z])/g, (_, c) => ' ' + c.toUpperCase());
  return short.replace(/-/g, ' ');
}

// exact numbers: context window, longest answer, price per million tokens
function modelInfo(m) {
  if (!m) return '';
  const price = m.price_in == null ? '' : m.price_in === 0 && m.price_out === 0 ? T('бесплатно') : `${m.price_from ? '≥' : ''}$${m.price_in} / $${m.price_out}`;
  return [m.window ? T`окно ${tokens(m.window)}` : '', m.output ? T`ответ ${tokens(m.output)}` : '', price].filter(Boolean).join(' · ');
}

function modelsFor(key) {
  const custom = S.settings.providers.find((p) => p.id === key);
  if (custom) return S.models[custom.kind] || [];
  return S.models[/^claude\d*$/.test(key) ? 'claude' : key] || [];
}

// ---------- popups ----------

function closePopup() {
  document.querySelector('.popup')?.remove();
}

function popup(anchor, content) {
  const same = document.querySelector('.popup')?.anchor === anchor;
  closePopup();
  if (same) return;
  const box = el('div', 'popup', content);
  box.anchor = anchor;
  box.addEventListener('click', (e) => e.stopPropagation());
  document.body.append(box);
  const r = anchor.getBoundingClientRect();
  box.style.left = Math.max(8, Math.min(r.left, innerWidth - box.offsetWidth - 8)) + 'px';
  box.style.top = Math.max(8, r.top - box.offsetHeight - 6) + 'px';
}

// the limit closest to running out
function topLimit(key) {
  return S.limits[key]?.limits?.reduce((a, b) => (a && a.used_percent >= b.used_percent ? a : b), null);
}

function limitPopup(key) {
  return el('div', '', el('b', '', T`Лимиты · ${provider(key).name}`), ...limitRows(key));
}

const WINDOW_FROM = { log: T('из журнала'), docs: T('из документации модели'), opencode: T('из OpenCode') };

function contextPopup(p) {
  const s = p.session;
  const threshold = S.settings.limits[s.provider]?.context;
  const limit = s.window || threshold;
  const bar = el('i');
  bar.style.transform = `scaleX(${limit ? Math.min(1, s.context / limit) : 0})`;
  return el('div', '',
    el('b', '', T('Контекст')),
    kv(T('Занято'), s.context ? (limit ? T`${tokens(s.context)} из ${tokens(limit)} (${Math.round((100 * s.context) / limit)}%)` : T`${tokens(s.context)} токенов`) : T('неизвестно')),
    limit ? el('div', 'meter', bar) : el('div', 'note', T('Размер окна эта программа не записывает. Задайте порог в настройках, и появится процент.')),
    s.window ? kv(T('Окно модели'), tokens(s.window)) : null,
    s.window && WINDOW_FROM[s.window_from] ? kv(T('Откуда окно'), WINDOW_FROM[s.window_from]) : null,
    threshold ? kv(T('Ваш порог'), tokens(threshold)) : null,
    threshold && s.context ? kv(T('До порога'), tokens(Math.max(0, threshold - s.context))) : null,
    el('div', 'note', T('Разбивку по сообщениям, инструментам и памяти программы в свои журналы не пишут.')));
}

// ---------- menu in the corner ----------

function menu(anchor) {
  const item = (label, hint, click) => {
    const b = el('button', 'menu-item', el('span', 'grow', label), el('span', 'dim', hint));
    b.onclick = () => { closePopup(); click(); };
    return b;
  };
  const busiest = railKeys().filter(hasLimits).map((k) => [k, topLimit(k)]).filter(([, l]) => l).sort((a, b) => b[1].used_percent - a[1].used_percent)[0];
  popup(anchor, el('div', 'menu',
    item(T('Настройки'), 'Ctrl+,', () => show('settings')),
    item(T('Новая сессия'), 'Ctrl+N', () => newSession()),
    item(T('Использование'), busiest ? `${provider(busiest[0]).short}: ${Math.round(busiest[1].used_percent)} %` : '', () => show('home')),
    item(T('Помощь'), '', helpDialog)));
}

function helpDialog() {
  const dialog = $('dialog');
  const line = (k, v) => el('div', 'kv', el('span', '', k), el('span', '', v));
  dialog.replaceChildren(el('h3', '', T('Как пользоваться')),
    line(T('Открыть чат'), T('щёлкнуть по сессии в списке')),
    line(T('Ещё один чат на экран'), T('кнопка «+» или Ctrl+щелчок')),
    line(T('Поменять местами'), T('тянуть за заголовок чата')),
    line(T('Изменить размер'), T('тянуть за правый нижний угол')),
    line(T('Вернуть размер'), T('двойной щелчок по углу')),
    line(T('Прикрепить файл'), T('«＋», вставка из буфера или перетаскивание')),
    line(T('Настройки'), 'Ctrl+,'),
    line(T('Новая сессия'), 'Ctrl+N'),
    el('div', 'row-line end', button(T('Закрыть'), () => dialog.close(), 'primary')));
  dialog.showModal();
}

// ---------- moving a chat to another model or provider ----------

const canStart = () => railKeys().filter((k) => !['openrouter', 'nvidia'].includes(k) && !S.settings.providers.some((p) => p.id === k && p.kind === 'model'));

// provider, model and thinking level, as three lists
function targetPicker(current) {
  const keys = canStart();
  const prov = select(keys.map((k) => [k, provider(k).name]), keys.includes(current) ? current : keys[0], () => fill());
  const model = select([], '', () => efforts());
  const effort = select([], '');
  const logoBox = el('span', 'logo');
  prov.iconFor = (key) => logo(key);
  model.iconFor = (id) => modelLogo(id, prov.value);
  const options = (node, pairs) => node.replaceChildren(...pairs.map(([v, label, info]) => { const o = el('option', '', label); o.value = v; if (info) o.dataset.info = info; return o; }));
  const efforts = () => {
    const found = modelsFor(prov.value).find((m) => m.id === model.value);
    options(effort, [['', T('по умолчанию')], ...(found?.efforts || []).map((e) => [e, EFFORTS[e] || e])]);
    logoBox.replaceChildren(modelLogo(model.value, prov.value));
  };
  const fill = () => {
    options(model, [['', T('по умолчанию')], ...modelsFor(prov.value).map((m) => [m.id, modelName(m.id), modelInfo(m)])]);
    efforts();
  };
  fill();
  return { nodes: [field(T('Провайдер'), el('span', 'row-line', logoBox, prov)), field(T('Модель'), model), field(T('Уровень размышления'), effort)], value: () => ({ provider: prov.value, model: model.value, effort: effort.value }) };
}

async function transcript(id) {
  let page = await invoke('chat', { id, before: null, after: null });
  let messages = page.messages;
  for (let i = 0; i < 4 && page.start > 0 && messages.length < 200; i++) {
    page = await invoke('chat', { id, before: page.start, after: null });
    messages = page.messages.concat(messages);
  }
  const parts = messages.filter((m) => m.role === 'user' || m.role === 'assistant').map((m) => T`${m.role === 'user' ? T('Человек') : T('Помощник')}: ${m.text}`);
  return parts.join('\n\n').slice(-40000);
}

function transferDialog(p, to) {
  const dialog = $('dialog');
  const target = targetPicker(to || p.session.provider);
  const error = el('p', 'bad');
  const go = button(T('Перенести'), async () => {
    go.disabled = true;
    try {
      const history = await transcript(p.id);
      const to = target.value();
      const text = T`Это продолжение разговора, начатого в другой программе (${provider(p.session.groups[0]).name}). Ниже его история. Прочитай, коротко подтверди, на чём остановились, и жди следующего сообщения.\n\n${history}`;
      await startSession({ ...to, cwd: p.session.cwd, text, write: false, files: [] });
      dialog.close();
    } catch (e) {
      error.textContent = String(e);
      go.disabled = false;
    }
  }, 'primary');
  dialog.replaceChildren(el('h3', '', T('Перенести чат')), ...target.nodes,
    el('p', 'note', T('Будет создана новая сессия с текстом этого разговора (до 40 тысяч знаков с конца). Текст уйдёт выбранному провайдеру. Старая сессия останется как есть.')),
    error, el('div', 'row-line end', button(T('Отмена'), () => dialog.close()), go));
  dialog.showModal();
}
