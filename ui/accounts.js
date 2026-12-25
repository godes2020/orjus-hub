'use strict';

// Claude accounts and what was found on this PC (both live in the settings screen)

const copyButton = (text) => button(T('Скопировать'), () => navigator.clipboard.writeText(text).then(() => toast(T('Скопировано'))));
const command = (text) => el('div', 'command', el('code', 'grow', text), copyButton(text));

// Shown only where a message would be sent: sending needs a sign-in in the terminal
function signinNote(key) {
  if (!S.limits[key]?.signin) return null;
  const account = S.accounts?.find((a) => a.id === key);
  const line = account && !account.main ? `${psFolder(account.path)}; claude auth login` : 'claude auth login';
  return el('div', 'row-line signin-note', el('span', 'note grow', T('Чтобы отправлять, войдите в этот аккаунт в терминале.')),
    button(T('Войти'), () => invoke('account_login', { id: key }).catch((e) => toast(String(e), true))), button(T('Скопировать команду'), () => navigator.clipboard.writeText(line).then(() => toast(T('Скопировано')))));
}

async function reloadAccounts() {
  S.settings = await invoke('settings_get');
  S.found = await invoke('sources_found');
  S.accounts = await invoke('accounts_list');
  await refreshSessions();
  drawRail();
  drawSettings();
}

const psFolder = (path) => `$env:CLAUDE_CONFIG_DIR="${path}"`;

function accountRow(a) {
  const status = el('span', 'dim', S.accountState[a.id] || '');
  const check = button(T('Проверить вход'), async () => {
    check.disabled = true;
    check.textContent = T('Проверяю…');
    try {
      const v = await invoke('account_status', { id: a.id });
      S.accountState[a.id] = v.loggedIn ? T`вход выполнен${v.plan ? ' · ' + v.plan : ''}` : T('в терминале вход не выполнен');
      if (v.loggedIn) delete S.limits[a.id];
    } catch (e) {
      S.accountState[a.id] = String(e);
    }
    // the same answer twice must still be seen as an answer
    toast(`${provider(a.id).name}: ${S.accountState[a.id]}`);
    drawSettings();
  });
  const row = el('div', 'prov', logo(a.id), el('span', 'grow ellipsis', el('b', '', provider(a.id).name), el('div', 'note', a.path)), status,
    button(T('Войти'), () => invoke('account_login', { id: a.id }).catch((e) => toast(String(e), true))), check,
    !a.main && button(T('Убрать'), () => askRemove(a)));
  return accent(row, a.id);
}

function askRemove(a) {
  ask(T`Убрать «${provider(a.id).name}» из списка?`, T('Папка и чаты останутся на диске. Вернуть аккаунт можно здесь же, в «Скрытых аккаунтах».'), T('Убрать'), async () => {
    try {
      await invoke('account_remove', { id: a.id });
      S.filter = 'all';
      await reloadAccounts();
      toast(T('Убран из списка. Папка и чаты остались на диске.'));
    } catch (e) {
      toast(String(e), true);
    }
  });
}

function hiddenRows() {
  if (!S.settings.hidden?.length) return [];
  return [el('div', 'note', T('Скрытые аккаунты')), ...S.settings.hidden.map((path) => el('div', 'prov', el('span', 'grow ellipsis note', path),
    button(T('Вернуть'), async () => {
      try {
        await invoke('account_show', { path });
        await reloadAccounts();
      } catch (e) {
        toast(String(e), true);
      }
    })))];
}

function accountBlock() {
  if (!S.accounts) {
    invoke('accounts_list').then((list) => { S.accounts = list; drawSettings(); });
    return null;
  }
  const draft = S.draftAccount ||= { name: '', folder: '' };
  const name = input('text', draft.name, (v) => { draft.name = v; });
  name.placeholder = T('например: Работа');
  name.oninput = () => { draft.name = name.value; };
  const folder = input('text', draft.folder, (v) => { draft.folder = v; });
  folder.placeholder = T('пусто: создать новую папку');
  folder.oninput = () => { draft.folder = folder.value; };
  const add = button(T('Добавить Claude'), async () => {
    try {
      await invoke('account_add', { name: name.value, existing: folder.value });
      S.draftAccount = null;
      S.settingsError = '';
      await reloadAccounts();
      toast(T('Аккаунт добавлен. Теперь нажмите «Войти» в его строке.'));
    } catch (e) {
      toast(String(e), true);
    }
  }, 'primary');
  return el('section', 'card', el('h3', '', T('Аккаунты Claude')),
    el('p', 'note', T('У каждого аккаунта своя папка настроек. Вы входите сами в окне терминала: программа не видит пароль и не читает ключи. «Убрать» только прячет аккаунт, файлы остаются.')),
    ...S.accounts.map(accountRow),
    S.accounts.some((a) => a.main) && el('p', 'note', T('Вход в приложении Claude для компьютера здесь не считается: для отправки из Orjus Hub войдите один раз в терминале (кнопка «Войти»).')),
    ...hiddenRows(),
    field(T('Название нового аккаунта'), name),
    field(T('Уже есть папка? Впишите полный путь'), folder),
    add,
    guideBlock());
}

function guideBlock() {
  const home = '$env:USERPROFILE\\.claude-work2';
  const step = (title, ...body) => el('li', '', el('div', '', title), ...body);
  const details = el('details', 'guide', el('summary', '', el('b', '', T('Как подключить ещё один Claude'))),
    el('ol', '',
      step(T('Впишите название выше и нажмите «Добавить Claude». Программа создаст пустую папку для аккаунта.')),
      step(T('В строке нового аккаунта нажмите «Войти». Откроется терминал, затем страница входа в браузере.')),
      step(T('Если браузер сразу входит не в тот аккаунт, закройте страницу, откройте ссылку из терминала в приватном окне и войдите в нужный.')),
      step(T('Нажмите «Проверить вход». Должно появиться «вход выполнен».')),
      step(T('То же самое руками в PowerShell (вместо work2 ваша папка), последняя команда запускает claude:'), command(psFolder(home)), command('claude auth login'), command('claude auth status'), command('claude')),
      step(T('Вошли не туда: выйдите и войдите заново'), command('claude auth logout'))));
  details.open = !!S.guideOpen;
  details.addEventListener('toggle', () => { S.guideOpen = details.open; });
  return details;
}

// ---------- what was found ----------

const SERVER_ONLY = T('Переписки из веба и из приложений ChatGPT и claude.ai, а также запросы к OpenRouter и NVIDIA по ключу хранятся на их серверах. С этого компьютера их загрузить нельзя: видны только чаты программ, которые пишут историю на диск.');

async function scanReport() {
  S.scan = await invoke('scan_report');
  return S.scan;
}

function foundSummary() {
  const rows = Object.entries(S.scan?.providers || {}).filter(([, f]) => f.listed);
  return rows.map(([id, f]) => `${provider(id).short}: ${f.listed}`).join(' · ');
}

function foundBlock() {
  const all = Object.entries(S.scan?.providers || {});
  if (!all.length) return null;
  return el('section', 'card', el('h3', '', T('Найдено на этом компьютере')),
    ...all.map(([id, f]) => el('div', '',
      kv(provider(id).name, [T`чатов: ${f.listed} из ${f.files}`, f.empty && T`пустых и служебных: ${f.empty}`, f.failed.length && T`не прочитано: ${f.failed.length}`].filter(Boolean).join(' · '), f.failed.length ? 'bad' : ''),
      ...f.failed.slice(0, 20).map((path) => el('div', 'note bad', path)))),
    el('p', 'note', T('Субагенты скрыты в списке, пока не поставить галочку «показывать субагентов».')),
    el('p', 'note', SERVER_ONLY));
}
