// Раскрывает «:is(.a, .b)» в конце селектора: html.mk :is(.a, .b) → html.mk :is(.a), html.mk :is(.b).
// Вид тот же до точки, а искать стили быстрее в разы: правило со списком в конце браузер примеряет к КАЖДОМУ элементу страницы,
// с одним классом — только к элементам с этим классом. Вес селектора (специфичность) сохраняется добавкой :not(._).
const OPEN = '([', CLOSE = ')]';
function cut(s, sep) { const o = []; let d = 0, q = '', a = 0; for (let i = 0; i < s.length; i++) { const c = s[i]; if (c === '\\') { i++; continue; } if (q) { if (c === q) q = ''; continue; } if (c === '"' || c === "'") q = c; else if (OPEN.includes(c)) d++; else if (CLOSE.includes(c)) d--; else if (!d && sep.includes(c)) { o.push(s.slice(a, i)); a = i + 1; } } o.push(s.slice(a)); return o; }
const close = (s, i) => { let d = 0, q = ''; for (; i < s.length; i++) { const c = s[i]; if (c === '\\') { i++; continue; } if (q) { if (c === q) q = ''; continue; } if (c === '"' || c === "'") q = c; else if (c === '(') d++; else if (c === ')' && !--d) return i; } return -1; };
const cmp = (a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2];
const max = (l) => l.map(spec).reduce((a, b) => (cmp(a, b) >= 0 ? a : b), [0, 0, 0]);
/** вес: [id, классы, теги] */
export function spec(s) {
  const r = [0, 0, 0], add = (x) => { for (let k = 0; k < 3; k++) r[k] += x[k]; }; let i = 0; s = s.trim();
  const id = () => { const m = /^(?:\\.|[\w-]|[^\x00-\x7f])+/.exec(s.slice(i)); if (!m) throw new Error('селектор: ' + s); i += m[0].length; return m[0]; };
  while (i < s.length) {
    const c = s[i];
    if (c === '#') { i++; id(); r[0]++; } else if (c === '.') { i++; id(); r[1]++; }
    else if (c === '[') { let q = ''; for (i++; i < s.length; i++) { if (q) { if (s[i] === q) q = ''; } else if (s[i] === '"' || s[i] === "'") q = s[i]; else if (s[i] === ']') break; } i++; r[1]++; }
    else if (c === ':') {
      const el = s[i + 1] === ':'; i += el ? 2 : 1; const n = id(); let arg = null; if (s[i] === '(') { const e = close(s, i); arg = s.slice(i + 1, e); i = e + 1; }
      if (el || /^(before|after|first-line|first-letter)$/.test(n)) r[2]++;
      else if (n === 'where') { /* 0 */ } else if (/^(is|not|has|-webkit-any)$/.test(n)) add(max(cut(arg, ','))); else if (/^nth-(last-)?child$/.test(n)) { r[1]++; const m = / of (.+)$/.exec(arg); if (m) add(max(cut(m[1], ','))); } else r[1]++;
    } else if (/[\s>+~*]/.test(c)) i++; else { id(); r[2]++; }
  }
  return r;
}
/** начало последней части селектора (после последнего пробела, «>», «+», «~») */
function tail(s) { let d = 0, q = '', a = 0; for (let i = 0; i < s.length; i++) { const c = s[i]; if (c === '\\') { i++; continue; } if (q) { if (c === q) q = ''; continue; } if (c === '"' || c === "'") q = c; else if (OPEN.includes(c)) d++; else if (CLOSE.includes(c)) d--; else if (!d && /[\s>+~]/.test(c)) a = i + 1; } return a; }
export function splitSel(s) {
  const a = tail(s), last = s.slice(a); if (!/:is\(/.test(last)) return [s];
  // у последней части уже есть свой класс или тег — браузер и так смотрит только на нужные элементы
  let i = 0, at = -1, end = -1; while (i < last.length) { if (/^:is\(/.test(last.slice(i))) { if (at < 0) { at = i; end = close(last, i + 3); i = end + 1; continue; } } if (last[i] === '(') { i = close(last, i) + 1; continue; } if (last[i] === '[') { i = last.indexOf(']', i) + 1; continue; } if (last[i] === '.' || last[i] === '#') return [s]; i++; }
  if (at < 0) return [s]; const args = cut(last.slice(at + 4, end), ',').map((x) => x.trim()).filter(Boolean); if (args.length < 2 || args.some((x) => x.includes('::'))) return [s];
  const top = max(args), head = s.slice(0, a) + last.slice(0, at), rest = last.slice(end + 1);
  if (args.some((x) => top[0] - spec(x)[0] > 0)) return [s];
  // добавить вес можно, убавить нельзя: если у части он «больше не там» (тег против класса), берём :where — его вес ноль
  return args.map((x) => { const w = spec(x), low = w.some((v, k) => v > top[k]), d = top.map((v, k) => (low ? v : v - w[k])); return low && top[0] ? null : head + (low ? ':where(' : ':is(') + x + ')' + ':not(._)'.repeat(d[1]) + ':not(_)'.repeat(d[2]) + rest; }).reduce((l, x) => (l && x ? [...l, x] : null), []) || [s];
}
// :has(> :is(.a, .b)) → :has(> .a, > .b): с классами напрямую браузер знает, какие вставки правило вообще могут задеть, а со списком
// примеряет его при ЛЮБОЙ вставке на страницу. Вес тот же: у обеих записей он по самой тяжёлой части
const openHas = (s) => s.replace(/:has\(\s*([>+~]?)\s*:is\(((?:\s*\.[\w-]+\s*,?)+)\)\)/g, (m, c, l) => ':has(' + l.split(',').map((x) => c + x.trim()).join(',') + ')');
// 31.12 color-mix() не знают macOS 11–12 и iPhone до iOS 16.2: без запасного значения там пропадал фон кнопок и плашек.
// Перед каждым таким значением — первый его цвет без смешивания; свои переменные (--x) — через @supports, иначе запасное не сработает
const plain = (v) => { let i; while ((i = v.indexOf('color-mix(')) >= 0) { const e = close(v, i + 9), p = cut(v.slice(i + 10, e), ','); v = v.slice(0, i) + (/\s0%$/.test(p[1]) ? (p[2] || 'transparent').trim() : p[1].trim()).replace(/\s+(?:[\d.]+%|var\(--[\w-]+\))$/, '') + v.slice(e + 1); } return v; };
function oldMix(sel, body) {
  if (!body.includes('color-mix(')) return sel + body; const own = [];
  const l = cut(body.slice(1, -1), ';').filter((x) => x.trim()).map((d) => { if (!d.includes('color-mix(')) return d; if (d.trim().startsWith('--')) { own.push(d); return plain(d); } return plain(d) + ';' + d; });
  return sel + '{' + l.join(';') + '}' + (own.length ? '@supports (color:color-mix(in srgb,red,red)){' + sel.trim() + '{' + own.join(';') + '}}' : '');
}
export function splitCss(css) {
  let out = '', i = 0, a = 0, n = 0;
  const skipTo = (j) => { let d = 0, q = ''; for (; j < css.length; j++) { const c = css[j]; if (c === '\\') { j++; continue; } if (q) { if (c === q) q = ''; continue; } if (c === '"' || c === "'") q = c; else if (c === '(') { const e = css.startsWith('url(', j - 3) && !/["']/.test(css[j + 1]) ? css.indexOf(')', j) : -1; if (e > 0) j = e; } else if (c === '{') d++; else if (c === '}' && !--d) return j + 1; } return j; };
  let q = '', par = 0;
  while (i < css.length) {
    const c = css[i];
    if (c === '/' && css[i + 1] === '*') { const e = css.indexOf('*/', i) + 2; out += css.slice(a, e); a = i = e; continue; }
    if (c === '\\') { i += 2; continue; } if (q) { if (c === q) q = ''; i++; continue; } if (c === '"' || c === "'") { q = c; i++; continue; }
    if (c === '(') par++; else if (c === ')') par--;
    if (!par && (c === ';' || c === '}')) { out += css.slice(a, i + 1); a = ++i; continue; }
    if (!par && c === '{') {
      const pre = css.slice(a, i), t = pre.trim();
      if (t[0] === '@' && /^@(media|supports|layer|container)/.test(t)) { out += css.slice(a, i + 1); a = ++i; continue; }
      const e = skipTo(i); if (t[0] === '@') { out += css.slice(a, e); a = i = e; continue; }
      const src = pre, pre2 = openHas(pre), l = cut(pre2, ','), r = l.flatMap((x) => splitSel(x.trim())); if (r.length !== l.length) n++; out += oldMix(r.length !== l.length ? r.join(',') : pre2 === src ? pre : pre2, css.slice(i, e)); a = i = e; continue;
    }
    i++;
  }
  return { css: out + css.slice(a), rules: n };
}
