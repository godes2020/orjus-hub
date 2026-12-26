'use strict';

const kv = (k, v, cls) => el('div', 'kv', el('span', '', k), el('span', cls || '', v));

function meter(limit, max) {
  const used = Math.min(100, Math.max(0, limit.used_percent));
  const bar = el('i');
  bar.style.transform = `scaleX(${used / 100})`;
  return el('div', '',
    kv(limit.name, T`занято ${Math.round(used)}%, осталось ${Math.round(100 - used)}%`, max && used >= max ? 'bad' : ''),
    el('div', 'meter', bar),
    el('div', 'note', T('сброс: ') + (limit.resets_at ? when(limit.resets_at) : limit.reset || T('неизвестно')) + (max ? T` · ваш порог ${max}%` : '')));
}

function card(key, title, ...body) {
  return accent(el('article', 'card', el('div', 'card-head', logo(key), el('b', '', title)), ...body), key);
}

function sessionFacts(key) {
  const list = (S.sessions || []).filter((s) => s.groups.includes(key));
  const running = list.filter((s) => s.state === 'busy').length;
  const today = list.filter((s) => s.modified * 1000 >= new Date().setHours(0, 0, 0, 0)).length;
  const last = list.find((s) => s.model);
  return [
    kv(T('Сейчас работает'), S.sessions ? num(running) : '…', running ? 'ok' : ''),
    kv(T('Сессий сегодня / всего'), S.sessions ? `${today} / ${list.length}` : '…'),
    kv(T('Последняя модель'), last?.model || T('неизвестно')),
    list[0] && kv(T('Последняя сессия'), contextText(list[0])),
  ];
}

// only Claude accounts and Codex report how much of the plan is used
const hasLimits = (key) => key === 'codex' || (S.found.claude.includes(key) && key !== 'free');

// what was spent here, counted from the logs: known for every provider, unlike the plan's remainder
function usageRows(key) {
  if (!S.usage) return [el('div', 'note', T('Считаю расход по журналам…'))];
  const u = S.usage[key];
  const line = (name, sum) => {
    const row = kv(name, sum?.answers ? T`${tokens(sum.new)} токенов · ответов ${sum.answers}` : '0');
    if (sum?.answers) row.title = T`Из кэша прочитано ещё ${tokens(sum.cache)}`;
    return row;
  };
  const rows = [line(T('Расход за 5 часов'), u?.h5), line(T('Расход за 7 дней'), u?.week)];
  rows.push(el('div', 'note', T('Посчитано по журналам этого ПК. Это расход, а не остаток лимита.')));
  return rows;
}

function limitRows(key) {
  return [...planRows(key), ...usageRows(key)];
}

function planRows(key) {
  if (!hasLimits(key)) return [kv(T('Лимит подписки'), T('провайдер не сообщает'))];
  const state = S.limits[key];
  const t = S.settings.limits[key] || {};
  if (!state) return [el('div', 'note', T('Спрашиваю лимиты…'))];
  if (state.signin) {
    const app = (S.sessions || []).some((s) => s.provider === key && s.via === 'app');
    const row = kv(T('Лимиты'), T('неизвестно'));
    row.title = T('Остаток лимита программа узнаёт через Claude в терминале, а в нём для этого аккаунта вход не выполнен.');
    return [app ? kv(T('Вход'), T('через приложение Claude'), 'ok') : null, row].filter(Boolean);
  }
  if (state.error) return [kv(T('Лимиты'), T('неизвестно')), el('div', 'note', state.error)];
  return state.limits.map((l) => meter(l, l.id === 'session' ? t.session : l.id === 'week' ? t.week : null));
}

function gatewayCards() {
  const st = S.free?.status;
  if (!st) return [];
  const chain = (prefix) => {
    const found = new Set();
    for (const t of st.tiers || []) for (const m of [t.current, ...(t.fallbacks || [])]) if (m?.startsWith(prefix)) found.add(m.slice(prefix.length));
    return [...found];
  };
  const models = (prefix) => chain(prefix).map((m) => kv(T('модель'), m));
  const or = st.openRouter;
  const reset = new Date();
  reset.setUTCHours(24, 0, 0, 0);
  return [
    card('free', T('Шлюз бесплатных моделей'),
      kv(T('Прокси'), st.proxyUp ? T`работает, порт ${st.port}` : T('выключен'), st.proxyUp ? 'ok' : ''),
      kv(T('Первой берётся'), st.tiers?.[0]?.current || T('неизвестно')),
      kv(T('Вызовы сегодня'), T`${num(st.usage?.today?.calls)} (ошибок ${num(st.usage?.today?.failed)})`),
      kv(T('Токены сегодня'), `${num(st.usage?.today?.inTokens)} / ${num(st.usage?.today?.outTokens)}`),
      kv(T('Запросов за окно'), T`${num(st.rate?.usedInWindow)} из ${num(st.rate?.limit)} за ${num(st.rate?.windowSec)} с`)),
    card('openrouter', 'OpenRouter', ...sessionFacts('openrouter'), ...usageRows('openrouter'), ...(or && !or.error ? [
      kv(T('Потрачено всего'), money(or.usage)),
      kv(T('Сегодня'), money(or.usage_daily)),
      kv(T('Лимит ключа'), or.limit == null ? T('без лимита') : money(or.limit)),
      kv(T('Остаток'), or.limit_remaining == null ? T('неизвестно') : money(or.limit_remaining)),
      kv(T('Суточный сброс'), when(reset.getTime() / 1000)),
    ] : [kv(T('Ключ'), T('неизвестно')), el('div', 'note', or?.error || T('Шлюз не вернул данные'))]), ...models('open_router/')),
    card('nvidia', 'NVIDIA NIM', ...sessionFacts('nvidia'), ...usageRows('nvidia'), kv(T('Остаток лимита'), T('неизвестно')), el('div', 'note', T('NVIDIA не отдаёт остаток.')), ...models('nvidia_nim/')),
  ];
}

function sessionRow(s) {
  const row = el('button', 'tr', logo(s.groups[0]), el('span', 'grow ellipsis', s.title), el('span', 'dim ellipsis', s.project), el('span', 'dim', when(s.modified)), el('span', 'dot ' + s.state));
  row.onclick = () => openPane(s, true);
  return accent(row, s.groups[0]);
}

const table = (rows, empty) => el('div', 'table', ...(rows.length ? rows : [el('div', 'tr dim', empty)]));

function drawOverview() {
  const box = $('overview');
  if (box.hidden) return;
  const top = box.scrollTop;
  const midnight = new Date().setHours(0, 0, 0, 0);
  const all = S.sessions || [];
  const today = all.filter((s) => s.modified * 1000 >= midnight);
  const running = all.filter((s) => s.state === 'busy');
  const history = (S.free?.history || []).filter((h) => Date.parse(h.ts) >= midnight).reverse();
  const gateway = gatewayCards();
  const cards = railKeys().filter((k) => !gateway.length || !['openrouter', 'nvidia', 'free'].includes(k))
    .map((k) => card(k, provider(k).name, ...sessionFacts(k), ...limitRows(k)));
  const procs = (S.procs || []).map((p) => accent(el('div', 'tr', logo(p.kind === 'gateway' ? 'free' : p.kind === 'chatgpt' ? 'codex' : p.kind), el('span', 'grow', p.name), el('span', 'dim', T`${p.count} проц.`), el('span', 'dim', T`${num(p.memory_mb)} МБ`)), p.kind));
  box.replaceChildren(
    el('h2', '', T('Обзор')),
    el('p', 'dim', S.sessions ? T`Работает сессий: ${running.length}. Сегодня менялись: ${today.length}.` : (S.error || T('Читаю сессии, первый раз это занимает несколько секунд…'))),
    el('div', 'cards', ...cards, ...gateway),
    el('h3', '', T('Работают сейчас')), table(running.map(sessionRow), T('Никто не работает')),
    el('h3', '', T('Процессы на этом ПК')), table(procs, S.procs ? T('Процессов нет') : T('Смотрю…')),
    el('h3', '', T('Задачи за сегодня')), table(today.slice(0, 40).map(sessionRow), T('Сегодня задач не было')),
    today.length > 40 && el('p', 'note', T`Показаны 40 из ${today.length}, остальные в списке слева.`),
    el('h3', '', T('Вызовы бесплатных моделей сегодня')),
    table(history.map((h) => el('div', 'tr', el('span', 'dim', when(Date.parse(h.ts) / 1000)), el('span', 'grow ellipsis', h.task || ''), el('span', 'dim', (h.models || []).filter(Boolean).join(', ') || h.tier || ''), el('span', h.ok ? 'ok' : 'bad', h.ok ? T('успех') : T('ошибка')))), S.free ? T('Вызовов не было') : T('Читаю журнал…')),
  );
  // animate cards only on first paint, not on every refresh
  if (box.dataset.painted) for (const c of box.querySelectorAll('.card, .meter i')) c.style.animation = 'none';
  box.dataset.painted = '1';
  box.scrollTop = top;
}
