'use strict';

// own rounded lists, tooltips and menus instead of the system ones; text goes in through textContent only

const layer = (cls, near) => {
  const box = document.createElement('div');
  box.className = cls;
  // inside an open dialog the popup must belong to it, the popover lifts it above everything
  (near?.closest('dialog') || document.body).append(box);
  box.popover = 'manual';
  box.showPopover();
  return box;
};

// below the anchor, above when there is no room, never outside the window
function place(box, anchor, gap) {
  const r = anchor.getBoundingClientRect();
  const h = box.offsetHeight;
  const below = innerHeight - r.bottom - gap - 8;
  const up = h > below && r.top > below;
  box.style.maxHeight = Math.max(120, up ? r.top - gap - 8 : below) + 'px';
  box.style.left = Math.max(8, Math.min(r.left, innerWidth - box.offsetWidth - 8)) + 'px';
  box.style.top = (up ? Math.max(8, r.top - box.offsetHeight - gap) : r.bottom + gap) + 'px';
  box.classList.toggle('up', up);
}

// ---------- lists ----------

let menuOpen = null;

function closeMenu() {
  if (!menuOpen) return;
  const { box, anchor } = menuOpen;
  menuOpen = null;
  anchor.removeAttribute('aria-expanded');
  box.remove();
}

// items: [{ label, chosen, disabled, run }]
function openMenu(anchor, items) {
  closeMenu();
  if (!items.length) return;
  const box = layer('menu-list', anchor);
  box.setAttribute('role', 'listbox');
  box.onclick = (e) => e.stopPropagation();
  box.style.minWidth = anchor.getBoundingClientRect().width + 'px';
  const menu = { box, anchor, items, at: -1, typed: '', when: 0 };
  menu.nodes = items.map((item, i) => {
    const node = document.createElement('div');
    node.className = 'option' + (item.chosen ? ' chosen' : '') + (item.disabled ? ' off' : '');
    node.setAttribute('role', 'option');
    node.setAttribute('aria-selected', String(!!item.chosen));
    node.textContent = item.label;
    if (item.info) {
      const info = document.createElement('small');
      info.textContent = item.info;
      node.append(info);
    }
    if (item.icon) node.prepend(item.icon);
    node.onpointermove = () => mark(i);
    // the field keeps the focus, so the keyboard goes on working
    node.onmousedown = (e) => e.preventDefault();
    node.onclick = (e) => { e.stopPropagation(); e.preventDefault(); pickAt(i); };
    box.append(node);
    return node;
  });
  menuOpen = menu;
  anchor.setAttribute('aria-expanded', 'true');
  place(box, anchor, 5);
  mark(Math.max(0, items.findIndex((x) => x.chosen)));
}

function mark(i) {
  const m = menuOpen;
  if (!m || i < 0 || i >= m.items.length) return;
  m.nodes[m.at]?.classList.remove('at');
  m.at = i;
  m.nodes[i].classList.add('at');
  m.nodes[i].scrollIntoView({ block: 'nearest' });
}

function pickAt(i) {
  const item = menuOpen?.items[i];
  if (!item || item.disabled) return;
  closeMenu();
  item.run();
}

function selectItems(node) {
  return [...node.options].map((o) => ({
    label: o.textContent,
    info: o.dataset.info,
    icon: node.iconFor?.(o.value),
    chosen: o.selected,
    disabled: o.disabled,
    run: () => {
      node.value = o.value;
      node.dispatchEvent(new Event('input', { bubbles: true }));
      node.dispatchEvent(new Event('change', { bubbles: true }));
    },
  }));
}

function openSelect(node) {
  node.focus();
  openMenu(node, selectItems(node));
}

// text fields with suggestions (project folders)
function suggest(input, values) {
  input.autocomplete = 'off';
  const show = () => {
    const q = input.value.toLowerCase();
    const exact = values.includes(input.value);
    openMenu(input, values.filter((v) => exact || v.toLowerCase().includes(q)).map((v) => ({
      label: v,
      chosen: v === input.value,
      run: () => { input.value = v; input.dispatchEvent(new Event('change', { bubbles: true })); },
    })));
  };
  input.addEventListener('click', (e) => { e.stopPropagation(); show(); });
  input.addEventListener('input', show);
  input.addEventListener('blur', closeMenu);
}

addEventListener('mousedown', (e) => {
  const sel = e.target.closest?.('select');
  if (sel && !sel.disabled && e.button === 0) {
    e.preventDefault();
    if (menuOpen?.anchor === sel) closeMenu();
    else openSelect(sel);
    return;
  }
  if (menuOpen && !menuOpen.box.contains(e.target) && e.target !== menuOpen.anchor) closeMenu();
}, true);
// the click that follows must not reach the handlers that close other popups
// (only for the field itself: stopping it here for the list would keep it from the option too)
addEventListener('click', (e) => { if (e.target.closest?.('select')) e.stopPropagation(); }, true);

addEventListener('keydown', (e) => {
  const sel = e.target.tagName === 'SELECT' ? e.target : null;
  const m = menuOpen;
  const eat = () => { e.preventDefault(); e.stopPropagation(); };
  if (!m) {
    if (sel && ['Enter', ' ', 'ArrowDown', 'ArrowUp', 'F4'].includes(e.key)) { eat(); openSelect(sel); }
    return;
  }
  const typing = m.anchor.tagName === 'INPUT';
  if (e.key === 'Escape') { eat(); closeMenu(); }
  else if (e.key === 'Tab') closeMenu();
  else if (e.key === 'ArrowDown') { eat(); mark(Math.min(m.items.length - 1, m.at + 1)); }
  else if (e.key === 'ArrowUp') { eat(); mark(Math.max(0, m.at - 1)); }
  else if (e.key === 'Home' && !typing) { eat(); mark(0); }
  else if (e.key === 'End' && !typing) { eat(); mark(m.items.length - 1); }
  else if (e.key === 'Enter' || (e.key === ' ' && !typing)) { eat(); pickAt(m.at); }
  else if (!typing && e.key.length === 1 && !e.ctrlKey && !e.altKey) {
    eat();
    m.typed = Date.now() - m.when > 700 ? e.key.toLowerCase() : m.typed + e.key.toLowerCase();
    m.when = Date.now();
    const from = m.typed.length === 1 ? m.at + 1 : m.at;
    for (let k = 0; k < m.items.length; k++) {
      const i = (from + k) % m.items.length;
      if (m.items[i].label.toLowerCase().startsWith(m.typed)) return mark(i);
    }
  }
}, true);

addEventListener('resize', closeMenu);
addEventListener('scroll', (e) => { if (menuOpen && !menuOpen.box.contains(e.target) && e.target.contains?.(menuOpen.anchor)) closeMenu(); }, true);

// ---------- tooltips ----------

let tip = null;
let tipFor = null;
let tipTimer = 0;
const tipWatch = new MutationObserver((list) => { for (const x of list) takeTitle(x.target); if (tip && tipFor) showTip(); });

// the title moves to data-tip, so the system tooltip never appears
function takeTitle(node) {
  if (!node.hasAttribute('title')) return;
  const text = node.getAttribute('title');
  node.removeAttribute('title');
  node.dataset.tip = text;
  if (node.tagName === 'BUTTON' && text && !/\p{L}{2}/u.test(node.textContent)) node.setAttribute('aria-label', text);
}

function hideTip() {
  clearTimeout(tipTimer);
  tipWatch.disconnect();
  tip?.remove();
  tip = null;
  tipFor = null;
}

function showTip() {
  const text = tipFor?.dataset.tip;
  if (!text || !tipFor.isConnected || menuOpen) return;
  if (!tip) {
    tip = layer('tip', tipFor);
    tip.setAttribute('role', 'tooltip');
  }
  if (tip.textContent !== text) tip.textContent = text;
  place(tip, tipFor, 7);
}

function watchTip(start) {
  let found = null;
  for (let node = start; node && node.nodeType === 1; node = node.parentElement) {
    takeTitle(node);
    if (!found && node.dataset.tip !== undefined) found = node;
  }
  if (found === tipFor) return;
  hideTip();
  if (!found) return;
  tipFor = found;
  for (let node = found; node; node = node.parentElement) tipWatch.observe(node, { attributes: true, attributeFilter: ['title'] });
  tipTimer = setTimeout(showTip, 420);
}

addEventListener('pointerover', (e) => watchTip(e.target));
addEventListener('pointerout', (e) => { if (tipFor && !tipFor.contains(e.relatedTarget)) hideTip(); });
addEventListener('focusin', (e) => { if (e.target.matches?.(':focus-visible')) watchTip(e.target); });
addEventListener('focusout', hideTip);
addEventListener('pointerdown', hideTip, true);
addEventListener('scroll', hideTip, true);

// ---------- the right button ----------

// text fields keep the system menu (it is the only safe way to paste); elsewhere only our own "Copy"
addEventListener('contextmenu', (e) => {
  if (e.target.closest('input, textarea')) return;
  e.preventDefault();
  const text = String(getSelection());
  if (!text) return;
  const spot = { getBoundingClientRect: () => ({ left: e.clientX, right: e.clientX, top: e.clientY, bottom: e.clientY, width: 0 }), closest: (s) => e.target.closest(s), setAttribute() {}, removeAttribute() {} };
  openMenu(spot, [{ label: T('Копировать'), run: () => navigator.clipboard.writeText(text) }]);
});
