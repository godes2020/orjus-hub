// Markdown to DOM nodes. Text only ever goes in through text nodes: no HTML parsing, no remote loads.
'use strict';

function el(tag, cls, ...kids) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  for (const k of kids) if (k !== null && k !== undefined && k !== false) node.append(k);
  return node;
}

const INLINE = /(`[^`\n]+`)|(\*\*[^*\n]+(?:\*[^*\n]+)*\*\*)|(!?\[[^\]\n]*\]\([^)\s]+\))|(https?:\/\/[^\s<>"'`)\]]+)|(\*[^*\s][^*\n]*\*)/g;

function link(label, url) {
  // local paths and other schemes stay plain text
  if (!/^https?:\/\//i.test(url)) return el('code', '', label || url);
  const a = el('a', 'link', label || url);
  a.title = url;
  a.tabIndex = 0;
  a.dataset.url = url;
  return a;
}

function inline(text, into) {
  let last = 0;
  for (const m of text.matchAll(INLINE)) {
    into.append(text.slice(last, m.index));
    const [all, code, bold, md, bare] = m;
    if (code) into.append(el('code', '', code.slice(1, -1)));
    else if (bold) into.append(inline(bold.slice(2, -2), el('strong')));
    else if (md) {
      const cut = md.indexOf('](');
      // an image is shown as a link: nothing is loaded by itself
      into.append(link(md.slice(md.indexOf('[') + 1, cut), md.slice(cut + 2, -1)));
    } else if (bare) into.append(link('', bare));
    else into.append(inline(all.slice(1, -1), el('em')));
    last = m.index + all.length;
  }
  into.append(text.slice(last));
  return into;
}

function markdown(source) {
  const root = el('div', 'md');
  const lines = source.split(/\r?\n/);
  const cells = (l) => l.trim().replace(/^\||\|$/g, '').split('|').map((c) => c.trim());
  const special = /^(\s*```|#{1,4}\s|\s*[-*+]\s|\s*\d+[.)]\s|>|\s*\|.*\|\s*$|(-{3,}|\*{3,})\s*$)/;
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    let m;
    if ((m = line.match(/^\s*(`{3,})\s*(.*)$/))) {
      const body = [];
      for (i++; i < lines.length && !lines[i].trim().startsWith(m[1]); i++) body.push(lines[i]);
      i++;
      if (m[2]) root.append(el('div', 'lang', m[2].slice(0, 30)));
      root.append(el('pre', '', body.join('\n')));
    } else if (!line.trim()) {
      i++;
    } else if ((m = line.match(/^(#{1,4})\s+(.*)$/))) {
      root.append(inline(m[2], el('h' + m[1].length)));
      i++;
    } else if (/^(-{3,}|\*{3,})\s*$/.test(line)) {
      root.append(el('hr'));
      i++;
    } else if (/^\s*\|.*\|\s*$/.test(line) && /^\s*\|[\s:|-]+\|\s*$/.test(lines[i + 1] || '')) {
      const table = el('table');
      table.append(el('tr', '', ...cells(line).map((c) => inline(c, el('th')))));
      for (i += 2; i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i]); i++) {
        table.append(el('tr', '', ...cells(lines[i]).map((c) => inline(c, el('td')))));
      }
      root.append(table);
    } else if ((m = line.match(/^\s*([-*+]|\d+[.)])\s+/))) {
      const ordered = /\d/.test(m[1]);
      const list = el(ordered ? 'ol' : 'ul');
      if (ordered) list.start = parseInt(m[1], 10);
      const item = ordered ? /^\s*\d+[.)]\s+(.*)$/ : /^\s*[-*+]\s+(.*)$/;
      for (; i < lines.length && (m = lines[i].match(item)); i++) list.append(inline(m[1], el('li')));
      root.append(list);
    } else if (line.startsWith('>')) {
      const body = [];
      for (; i < lines.length && lines[i].startsWith('>'); i++) body.push(lines[i].replace(/^>\s?/, ''));
      root.append(inline(body.join('\n'), el('blockquote')));
    } else {
      const body = [line];
      for (i++; i < lines.length && lines[i].trim() && !special.test(lines[i]); i++) body.push(lines[i]);
      const p = el('p');
      p.style.whiteSpace = 'pre-wrap';
      root.append(inline(body.join('\n'), p));
    }
  }
  return root;
}
