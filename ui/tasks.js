'use strict';

// the board: the user and the models put tasks here and take them away
const COLUMNS = [['todo', T('Сделать'), '○'], ['progress', T('В работе'), '◐'], ['review', T('На проверке'), '◉'], ['done', T('Готово'), '✔']];
let dragTask = null;

async function taskOps(ops) {
  try {
    S.tasks = await invoke('tasks_apply', { ops });
  } catch (e) {
    toast(String(e), true);
  }
  drawTasks();
  drawRail();
}

async function refreshTasks() {
  const tasks = await invoke('tasks_get');
  if (JSON.stringify(tasks) === JSON.stringify(S.tasks)) return;
  S.tasks = tasks;
  drawTasks();
  drawRail();
}

function taskDialog(task, status) {
  const dialog = $('dialog');
  const title = input('text', task?.title);
  const note = el('textarea');
  note.rows = 5;
  note.value = task?.note || '';
  const column = select(COLUMNS.map(([k, n]) => [k, n]), task?.status || status || 'todo');
  dialog.replaceChildren(el('h3', '', task ? T`Задача ${task.id}` : T('Новая задача')), field(T('Название'), title), field(T('Подробности'), note), field(T('Колонка'), column),
    el('div', 'row-line end',
      task && button(T('Удалить'), () => { dialog.close(); ask(T`Удалить задачу «${task.title}»?`, T('Задача пропадёт с доски.'), T('Удалить'), () => taskOps([{ op: 'remove', id: task.id }])); }),
      task && button(T('Отдать нейронке'), () => { dialog.close(); newSession(task); }),
      el('span', 'grow'),
      button(T('Отмена'), () => dialog.close()),
      button(T('Сохранить'), () => {
        if (!title.value.trim()) return;
        dialog.close();
        taskOps([{ op: task ? 'update' : 'add', id: task?.id || '', title: title.value, note: note.value, status: column.value }]);
      }, 'primary')));
  dialog.showModal();
}

function taskCard(t) {
  const open = t.session && jobSession(t.session);
  const card = el('article', 'task',
    el('div', 'task-id', t.id, t.provider ? modelLogo(t.model, t.provider) : null),
    el('div', 'task-title', t.title),
    t.note ? el('div', 'note ellipsis', t.note) : null,
    open ? button(T('Открыть чат'), (e) => { e.stopPropagation(); openPane(open, true); }) : null);
  card.tabIndex = 0;
  card.draggable = true;
  card.onclick = () => taskDialog(t);
  card.onkeydown = (e) => { if (e.key === 'Enter') taskDialog(t); };
  card.addEventListener('dragstart', (e) => { dragTask = t; e.dataTransfer.setData('text/plain', t.id); });
  return card;
}

function drawTasks() {
  if (S.view !== 'tasks') return;
  $('tasks').replaceChildren(
    el('header', 'bar', el('b', 'grow', T('Задачи')), button(T('+ Новая задача'), () => taskDialog(), 'primary')),
    el('div', 'board', ...COLUMNS.map(([key, name, mark]) => {
      const list = S.tasks.filter((t) => t.status === key);
      const column = el('section', 'column ' + key,
        el('h3', '', `${mark} ${name} `, el('span', 'dim', list.length), el('span', 'grow'), iconButton('plus', T('Добавить сюда'), () => taskDialog(null, key))),
        ...list.map(taskCard));
      column.addEventListener('dragover', (e) => { if (dragTask) { e.preventDefault(); column.classList.add('drop'); } });
      column.addEventListener('dragleave', (e) => { if (!column.contains(e.relatedTarget)) column.classList.remove('drop'); });
      column.addEventListener('drop', (e) => {
        e.preventDefault();
        column.classList.remove('drop');
        if (dragTask && dragTask.status !== key) taskOps([{ op: 'update', id: dragTask.id, status: key }]);
        dragTask = null;
      });
      return column;
    })),
    el('p', 'note board-note', T('Нейронки ставят задачи из главного чата. Программа с доступом к командам может и сама: OrjusHub.exe task add "Название" (ещё list, move, remove).')));
}

// ---------- orchestrator chats ----------

const isHub = (id) => S.settings.hubs.some((h) => h.session === id);

function renameHub(from, to) {
  const hub = S.settings.hubs.find((h) => h.session === from);
  if (hub) { hub.session = to; saveSettings(); }
}

const BRIEFING = T`Ты главный чат в программе Orjus Hub. Твоя работа: разбивать задачу человека на части, ставить их на доску и раздавать другим нейросетям. Сам большие части не выполняй.

Чтобы что-то сделать, добавь в ответ блок кода с языком orjus, по одной команде JSON на строке:
\`\`\`orjus
{"do":"task.add","title":"Коротко о задаче","note":"Подробности"}
{"do":"task.move","id":"T-1","status":"done"}
{"do":"task.remove","id":"T-1"}
{"do":"delegate","provider":"ПРОВАЙДЕР","model":"","task":"Название","prompt":"Полное самостоятельное задание"}
\`\`\`
Колонки доски: todo, progress, review, done. Помощник не видит этот разговор, поэтому в prompt пиши всё нужное. Не отправляй помощникам пароли и ключи. Человек запускает поручения кнопкой; ответы помощников придут тебе следующим сообщением.`;

function newHub() {
  const dialog = $('dialog');
  const name = input('text', T`Главный ${S.settings.hubs.length + 1}`);
  const target = targetPicker('claude');
  const cwd = input('text', S.sessions?.find((s) => s.cwd)?.cwd || '');
  suggest(cwd, folderList());
  const goal = el('textarea');
  goal.rows = 4;
  goal.placeholder = T('Что нужно сделать');
  const error = el('p', 'bad');
  const go = button(T('Создать'), async () => {
    go.disabled = true;
    try {
      const to = target.value();
      const helpers = canStart().map((k) => `${k} (${provider(k).name})`).join(', ');
      const text = T`${BRIEFING}\nДоступные провайдеры для поля provider: ${helpers}.\n\nЗадача человека: ${goal.value.trim() || T('спроси, что нужно сделать')}`;
      await startSession({ ...to, cwd: cwd.value, text, write: false, files: [] }, { hub: name.value.trim() || T('Главный') });
      dialog.close();
    } catch (e) {
      error.textContent = String(e);
      go.disabled = false;
    }
  }, 'primary');
  dialog.replaceChildren(el('h3', '', T('Новый главный чат')), field(T('Название'), name), ...target.nodes, field(T('Папка проекта'), cwd), field(T('Задача'), goal), error,
    el('div', 'row-line end', button(T('Отмена'), () => dialog.close()), go));
  dialog.showModal();
}

function orjusBlocks(text) {
  return [...text.matchAll(/```orjus\s*\n([\s\S]*?)```/g)].map((m) => m[1]);
}

const hash = (s) => [...s].reduce((h, c) => (Math.imul(h, 31) + c.codePointAt(0)) | 0, 7).toString(36);

const helpers = [];
let autoRuns = 0;

// buttons (or automatic runs) for the commands an orchestrator wrote
function hubActions(p, m) {
  const hub = S.settings.hubs.find((h) => h.session === p.id);
  if (!hub) return null;
  const rows = [];
  for (const block of orjusBlocks(m.text)) {
    const key = hash(m.ts + block);
    const commands = block.split('\n').map((line) => { try { return JSON.parse(line); } catch (_) { return null; } }).filter((c) => c && typeof c.do === 'string').slice(0, 20);
    const str = (v) => (typeof v === 'string' ? v : '');
    const board = commands.filter((c) => c.do.startsWith('task.'));
    if (board.length && !hub.done.includes(key + 't')) {
      hub.done.push(key + 't');
      saveSettings();
      taskOps(board.map((c) => ({ op: { 'task.add': 'add', 'task.move': 'update', 'task.remove': 'remove' }[c.do] || c.do, id: str(c.id), title: c.title === undefined ? null : str(c.title), note: c.note === undefined ? null : str(c.note), status: c.status === undefined ? null : str(c.status) })));
    }
    if (board.length) rows.push(el('div', 'note', T`Доска задач обновлена: ${board.length}`));
    commands.filter((c) => c.do === 'delegate').slice(0, 5).forEach((c, i) => {
      const id = `${key}-${i}`;
      const to = canStart().includes(c.provider) ? c.provider : '';
      const done = hub.done.includes(id);
      const run = button(done ? T('Запущено') : T('Запустить'), () => delegate(p, hub, c, to, id, run), 'primary');
      run.disabled = done || !to;
      rows.push(el('div', 'order', modelLogo(str(c.model), to || 'free'), el('span', 'grow', el('b', '', to ? provider(to).name : T`Неизвестный провайдер: ${str(c.provider)}`), el('div', 'note', str(c.task) || str(c.prompt).slice(0, 120))), run));
      if (!done && to && hub.auto && autoRuns < 20) {
        autoRuns++;
        delegate(p, hub, c, to, id, run);
      }
    });
  }
  return rows.length ? el('div', 'orders', ...rows) : null;
}

async function delegate(p, hub, command, to, id, run) {
  if (hub.done.includes(id)) return;
  hub.done.push(id);
  run.disabled = true;
  run.textContent = T('Запускаю…');
  const title = String(command.task || command.prompt || '').slice(0, 200);
  try {
    const job = await invoke('create', { provider: to, cwd: p.session.cwd, model: typeof command.model === 'string' ? command.model : '', effort: '', text: String(command.prompt || title), write: hub.write, files: [] });
    S.jobs[job] = { running: true, error: '', session: '' };
    S.tasks = await invoke('tasks_get');
    const known = S.tasks.find((t) => t.title === title && t.status !== 'done');
    await taskOps([{ op: known ? 'update' : 'add', id: known?.id || '', title, status: 'progress', provider: to }]);
    helpers.push({ job, hub: hub.session, task: known?.id || S.tasks.at(-1)?.id, to, answer: null });
    run.textContent = T('Запущено');
  } catch (e) {
    hub.done.splice(hub.done.indexOf(id), 1);
    run.disabled = false;
    run.textContent = T('Запустить');
    toast(String(e), true);
  }
  saveSettings();
}

// collect the helpers' answers and hand them back to the chat that asked
async function pollHelpers() {
  for (const h of helpers) {
    const job = S.jobs[h.job];
    if (h.answer !== null || job?.running) continue;
    await refreshSessions();
    const session = jobSession(job?.session);
    let answer = job?.error ? T`Ошибка: ${job.error}` : '';
    if (session) {
      const page = await invoke('chat', { id: session.id, before: null, after: null });
      answer = page.messages.filter((m) => m.role === 'assistant').at(-1)?.text.slice(0, 4000) || answer;
      await taskOps([{ op: 'update', id: h.task, session: session.id, status: job?.error ? 'todo' : 'review' }]);
    }
    h.answer = answer || T('Ответа нет');
  }
  for (const hub of S.settings.hubs) {
    const mine = helpers.filter((h) => h.hub === hub.session);
    if (!mine.length || mine.some((h) => h.answer === null)) continue;
    const pane = panes.find((p) => p.id === hub.session);
    if (!pane || S.jobs[pane.job]?.running) continue;
    const report = mine.map((h) => T`Ответ помощника ${provider(h.to).name} по задаче ${h.task}:\n${h.answer}`).join('\n\n');
    if (hub.auto && autoRuns < 20) sendMessage(pane, report);
    else {
      pane.input.value = report;
      grown(pane.input);
      toast(T('Ответы помощников готовы: они в поле ввода главного чата'));
    }
    for (const h of mine) helpers.splice(helpers.indexOf(h), 1);
  }
}
