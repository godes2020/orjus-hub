'use strict';

function every(ms, job) {
  const tick = async () => {
    try {
      if (!document.hidden) await job();
    } finally {
      setTimeout(tick, document.hidden ? 1000 : ms);
    }
  };
  tick();
}

$('search').addEventListener('input', (e) => { S.query = e.target.value; $('list').scrollTop = 0; applyFilter(); });
$('subs').addEventListener('change', (e) => { S.subs = e.target.checked; $('list').scrollTop = 0; applyFilter(); });
$('list').addEventListener('scroll', () => requestAnimationFrame(drawList), { passive: true });
window.addEventListener('resize', drawList);
$('new').onclick = () => newSession();
$('new-hub').onclick = newHub;
document.addEventListener('click', closePopup);
// a file dropped outside a chat must not replace the window
for (const type of ['dragover', 'drop']) document.addEventListener(type, (e) => { if (e.dataTransfer?.types.includes('Files')) e.preventDefault(); });
$('toggle-side').onclick = () => document.body.classList.toggle('no-side');

// the whole left part away, so only the chats are seen
function foldSide(hide = !document.body.classList.contains('no-panel')) {
  document.body.classList.toggle('no-panel', hide);
  localStorage.setItem('fold', hide ? '1' : '');
  drawList();
}
$('unfold').replaceChildren(icon('panel'));
$('unfold').onclick = () => foldSide(false);
foldSide(!!localStorage.getItem('fold'));
$('close-all').onclick = () => { while (panes.length) closePane(panes[0]); };

// links from chats open in the normal browser, and only on click
function openLink(event) {
  const a = event.target.closest?.('a.link');
  if (a) invoke('open_link', { url: a.dataset.url }).catch(() => {});
}
document.addEventListener('click', openLink);
document.addEventListener('keydown', (e) => {
  if (e.key === 'Enter') openLink(e);
  if (e.key === 'Escape') { closePopup(); if (e.target.tagName === 'TEXTAREA') e.target.blur(); }
  if (e.ctrlKey && e.key === ',') show('settings');
  if (e.ctrlKey && e.code === 'KeyB') { e.preventDefault(); foldSide(); }
  if (e.ctrlKey && e.code === 'KeyN' && !$('dialog').open) { e.preventDefault(); newSession(); }
});

async function start() {
  try {
    S.settings = await invoke('settings_get');
    S.found = await invoke('sources_found');
  } catch (e) {
    S.error = String(e);
  }
  // the settings file wins over what the page remembered
  const lang = S.settings.lang === 'ru' ? 'ru' : 'en';
  if (lang !== LANG) {
    localStorage.setItem('lang', lang);
    return location.reload();
  }
  applyTheme();
  show('home');
  const progress = setInterval(async () => {
    const r = await scanReport();
    if (!S.sessions && r.total) document.querySelector('#list-space .empty')?.replaceChildren(T`Читаю сессии: ${r.done} из ${r.total}`);
  }, 300);
  await refreshSessions();
  clearInterval(progress);
  await scanReport();
  if (S.sessions) toast(T`Найдено чатов — ${foundSummary()}`);
  invoke('models').then((m) => { S.models = m; syncPanes(); });
  await refreshTasks();
  // bring back the chats that were on screen last time
  let saved = [];
  try { saved = JSON.parse(localStorage.getItem('panes')) || []; } catch (_) { /* damaged: start empty */ }
  for (const item of saved.slice(0, MAX_PANES)) {
    const s = S.sessions?.find((x) => x.id === item.id);
    if (s) {
      const p = createPane(s);
      p.w = Number(item.w) || 0;
      p.h = Number(item.h) || 0;
      panes.push(p);
      loadChat(p);
    }
  }
  // with a lead chat set up, the app opens on it
  if (S.settings.hubs.length && S.view === 'home') show('hubs');
  drawRail();
  every(5000, refreshSessions);
  // a program installed or connected while the app is open
  every(20000, async () => {
    const found = await invoke('sources_found');
    const changed = JSON.stringify(found) !== JSON.stringify(S.found);
    S.found = found;
    await scanReport();
    if (changed) { drawRail(); toast(T`Найдено чатов — ${foundSummary()}`); }
  });
  every(1500, follow);
  every(1500, pollJobs);
  every(4000, refreshTasks);
  every(8000, async () => { S.procs = await invoke('processes'); drawOverview(); });
  every(60000, async () => { S.free = await invoke('free_gateway'); drawOverview(); });
  every(120000, async () => {
    S.usage = await invoke('usage');
    drawOverview();
    syncPanes();
  });
  every(300000, async () => {
    await Promise.all(railKeys().filter(hasLimits).map(async (k) => {
      S.limits[k] = await invoke('limits', { provider: k });
      drawOverview();
      syncPanes();
    }));
  });
}

start();
