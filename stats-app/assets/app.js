'use strict';
const SRV = 'https://pulse-online.pulsmusic.workers.dev', GH = 'https://api.github.com/repos/oqelon/pulsmusic.develop/releases?per_page=100&page=';
const $ = (s) => document.querySelector(s), mem = {}, N = window.N || { get: (k) => mem[k] || '', set: (k, v) => { mem[k] = v; }, tick() {}, ask() {}, copy() {}, paste: () => '' };
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => '&#' + c.charCodeAt(0) + ';'), fmt = (n) => String(Math.round(n)).replace(/\B(?=(\d{3})+$)/g, '\u00a0');
const get = (k, d) => { try { return JSON.parse(N.get(k)) || d; } catch { return d; } }, put = (k, v) => N.set(k, JSON.stringify(v));
const time = (t) => new Date(t).toLocaleTimeString('ru', { hour: '2-digit', minute: '2-digit', timeZone: 'Europe/Moscow' }), date = (t) => new Date(t).toLocaleDateString('ru', { day: 'numeric', month: 'long', timeZone: 'Europe/Moscow' });
const word = (n, a, b, c) => { n = Math.abs(n) % 100; const k = n % 10; return n > 10 && n < 20 ? c : k === 1 ? a : k > 1 && k < 5 ? b : c; };
const ic = (d) => `<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`, MARK = 'M71.5 23C71.5 49.7858 49.7858 71.5 23 71.5V74.5H71.5V123H74.5C74.5 96.2142 96.2142 74.5 123 74.5V71.5H74.5V23H71.5Z';
const TABS = [['now', 'Сейчас', `<svg width="24" height="24" viewBox="23 23 100 100" fill="currentColor"><path d="${MARK}"/></svg>`], ['users', 'Люди', ic('<circle cx="9" cy="8" r="3.5"/><path d="M2.5 19.5c.8-3.3 3.4-5 6.5-5s5.7 1.7 6.5 5M15.5 4.8a3.3 3.3 0 0 1 0 6.4M17.5 14.6c2 .7 3.4 2.3 4 4.9"/>')], ['dl', 'Загрузки', ic('<path d="M12 4v11M7 10.5l5 5 5-5M5 20h14"/>')], ['link', 'Переходы', ic('<path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/>')], ['work', 'Работа', ic('<path d="M3 12h4l2.5-6 4.5 12 2.5-6H21"/>')]];
const PL = { android: 'Android', win: 'Windows', mac: 'Mac', web: 'Веб' }, SCR = { pulse: 'Мой пульс', search: 'Поиск', likes: 'Любимое', lyrics: 'Тексты песен', studio: 'Studio', friends: 'Друзья', library: 'Медиатека', dna: 'DNA', profile: 'Профиль' }, SRC = { tg: 'Telegram', gh: 'GitHub', find: 'Поиск', direct: 'Напрямую', other: 'Остальное' }, ERR = { track: 'Не загрузился трек', net: 'Нет сети', login: 'Вход не удался', ui: 'Ошибка интерфейса' };
let tab = 'now', range = N.get('range') || 'week', dr = N.get('dr') || 'all', data = get('data', {}), dls = get('dls', null), err = '', at = Number(N.get('at')) || 0, ping = 0, busy = false, timer = 0;

// ---------- части экранов ----------
const rows = (L, max, unit = '') => { max = max || Math.max(1, ...L.map((x) => x[1])); return `<div class="rows">${L.map(([a, n, x]) => `<div class="r"><div class="rt"><span>${esc(a)}</span><b>${fmt(n)}${unit}</b>${x != null ? `<i>${x}</i>` : ''}</div><div class="bar"><u style="width:${n ? Math.min(100, Math.max(2, 100 * n / max)) : 0}%"></u></div></div>`).join('')}</div>`; };
const card = (h, b, r) => `<section class="c"><h2>${h}${r ? `<em>${r}</em>` : ''}</h2>${b}</section>`, no = (t) => `<p class="no">${t}</p>`, list = (h, L, t, r, m, u) => card(h, L.length ? rows(L, m, u) : no(t), r);
const pair = (L) => `<div class="pair">${L.map(([a, n, d, up]) => `<section class="c s"><small>${a}</small><strong>${n}</strong><i class="${up ? 'up' : ''}">${d}</i></section>`).join('')}</div>`;
const seg = (k, L, v) => `<div class="seg">${L.map(([i, t]) => `<button data-${k}="${i}" class="${v === i ? 'on' : ''}">${t}</button>`).join('')}</div>`, R3 = [['day', 'День'], ['week', 'Неделя'], ['month', 'Месяц']], AGO = { day: 'ко вчера', week: 'к прошлой неделе', month: 'к прошлому месяцу' };
const diff = (n, p) => { if (!p) return 'Сравнить пока не с чем'; const d = Math.round(100 * (n - p) / p); return d ? `<b class="${d > 0 ? 'up' : ''}">${d > 0 ? '+' : '−'}${Math.abs(d)} %</b> ${AGO[range]}` : 'Как ' + { day: 'вчера', week: 'на прошлой неделе', month: 'в прошлом месяце' }[range]; };
const map = (o, names) => Object.entries(o || {}).map(([k, n]) => [names ? names[k] || k : k, n]).sort((a, b) => b[1] - a[1]), from = (L, names) => (L || []).map((x) => [names ? names[x.k] || x.k : x.k, x.n]);
// линия: пропуски (null) — нет данных, их не рисуем нулём
function line(v, w, h, max, dash) {
  const n = v.length, p = v.map((y, i) => (y == null ? null : [i * w / (n - 1), h - 6 - (h - 12) * y / max])).filter(Boolean); if (!p.length) return ['', null, null];
  let d = `M${p[0][0].toFixed(1)} ${p[0][1].toFixed(1)}`; for (let i = 1; i < p.length; i++) { const m = ((p[i - 1][0] + p[i][0]) / 2).toFixed(1); d += `C${m} ${p[i - 1][1].toFixed(1)} ${m} ${p[i][1].toFixed(1)} ${p[i][0].toFixed(1)} ${p[i][1].toFixed(1)}`; } return [d, p[0], p[p.length - 1]];
}
function chart(v, h, ghost) {
  const w = innerWidth - (ghost ? 0 : 64), max = Math.max(1, ...v.filter((x) => x != null), ...(ghost || []).filter((x) => x != null)) * 1.08, [d, a, e] = line(v, w - (ghost ? 24 : 8), h, max); if (!d) return ''; const g = ghost ? line(ghost, w - 24, h, max)[0] : '';
  return `<svg class="ch" viewBox="0 0 ${w} ${h}" height="${h}"><defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#fff" stop-opacity=".16"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient></defs><path d="${d}L${e[0]} ${h}L${a[0]} ${h}Z" fill="url(#g)"/>${g ? `<path d="${g}" fill="none" stroke="#5c5c5c" stroke-width="2" stroke-dasharray="1 6" stroke-linecap="round"/>` : ''}<path d="${d}" fill="none" stroke="#fafafa" stroke-width="2.5" stroke-linecap="round"/><circle cx="${e[0]}" cy="${e[1]}" r="11" fill="#FF6B81" fill-opacity=".22"/><circle cx="${e[0]}" cy="${e[1]}" r="5" fill="#FF6B81"/></svg>`;
}
const hero = (p, n, sub, x = '') => `<div class="hero l"><p>${p}</p><div class="big${String(n).replace(/<.*/, '').length > 6 ? ' m' : ''}">${n}</div><p class="sub">${sub}</p>${x}</div>`;

// ---------- экраны ----------
const V = {
  now() {
    const d = data[range] || data.week, n = d && d.now; if (!n) return wait(); const i = (d.today || []).findLastIndex((x) => x != null), day = (d.today || []).slice(0, Math.max(2, i + 1)), hasDay = day.filter((x) => x != null).length > 1, v = map(n.v).filter((x) => x[0] !== '?'), pl = map(n.pl, PL), last = v.slice(3).reduce((s, x) => s + x[1], 0);
    return `<div class="hero"><p><span class="live"></span>Сейчас в «Пульсе»</p><div class="big">${fmt(n.n)}</div><p class="sub">${n.rec ? `Рекорд сегодня ${n.rec.n}, в ${time(n.rec.t)}` : 'Сегодня ещё никто не заходил'}</p>${hasDay ? chart(day, 150, (d.yest || []).slice(0, day.length)) + `<div class="ax"><span>00:00</span><span>Сейчас</span></div>` : ''}</div>`
      + list('Платформы', [...pl, ...(n.old ? [['До версии 0.90', n.old]] : [])], 'Сейчас никого нет в сети') + pair([['Слушают музыку', fmt(n.play), 'из ' + fmt(n.n) + ' в сети'], ['В «Пульс Studio»', fmt(n.st), 'на компьютерах']]) + (v.length || n.old ? card('Версии', rows([...v.slice(0, 3), ...(last + n.old ? [['Старше', last + n.old]] : [])])) : '');
  },
  users() {
    const d = data[range], u = d && d.users; if (!u) return seg('r', R3, range) + wait(); const m = Math.max(1, ...u.days.map((x) => x.n)), z = u.days.length > 7, wd = (t) => new Date(t + 36e5).toLocaleDateString('ru', { weekday: 'short', timeZone: 'Europe/Moscow' }).replace(/^./, (c) => c.toUpperCase());
    const bars = !u.days.some((x) => x.n) ? '' : `<div class="bars${z ? ' z' : ''}">${u.days.map((x, i, a) => `<div><u class="${i === a.length - 1 ? 'hi' : ''}" style="height:${Math.round(142 * x.n / m)}px"></u><small>${z ? (i % 7 === 1 ? new Date(x.t + 36e5).getDate() : '') : wd(x.t)}</small></div>`).join('')}</div>`, back = Math.max(0, u.n - u.fresh), k = u.keep || [], K = [['На следующий день', 0], ['Через неделю', 1], ['Через месяц', 2]].filter(([, i]) => k[i] && k[i].of >= 5).map(([t, i]) => [t, Math.round(100 * k[i].n / k[i].of)]), df = u.fresh - u.freshPrev;
    return seg('r', R3, range) + hero({ day: 'Заходили сегодня', week: 'Заходили за неделю', month: 'Заходили за месяц' }[range], fmt(u.n), diff(u.n, u.prev), bars) + pair([['Новые', fmt(u.fresh), u.freshPrev ? { day: 'вчера ', week: 'неделей раньше ', month: 'месяцем раньше ' }[range] + fmt(u.freshPrev) : 'впервые открыли', u.freshPrev && df > 0], ['Вернулись', fmt(back), u.n ? Math.round(100 * back / u.n) + ' % всех' : 'пока никого']])
      + list('Остаются после установки', K, 'Появится, когда после первых пяти установок пройдёт день', '', 100, ' %') + list('Что открывают', from(u.used, SCR), 'Пока нет данных', '', Math.max(1, u.n));
  },
  dl() {
    const S = [['week', 'Неделя'], ['month', 'Месяц'], ['all', 'Всё время']]; if (!dls) return seg('dr', S, dr) + wait(); const tot = dls.win + dls.mac + dls.android, d = data[dr === 'all' ? range : dr], b = dr !== 'all' && d && d.dl.base, real = b && Date.now() - b.t > 864e5, P = ['android', 'win', 'mac'].map((k) => [PL[k], real ? Math.max(0, dls[k] - b[k]) : dls[k]]).sort((x, y) => y[1] - x[1]), sum = P.reduce((s, x) => s + x[1], 0), L = dls.vers[0], up = d && d.dl.upd;
    const top = dr === 'all' ? hero('Скачали приложение', fmt(tot), 'Все версии, по данным GitHub') + card('Платформы', rows(P)) : real ? hero('Скачали приложение', fmt(sum), 'С ' + date(b.t)) + card('Платформы', rows(P)) : card('По дням', no('Счёт начался сегодня. Первые числа появятся завтра'));
    return seg('dr', S, dr) + top + (L ? card('Версия ' + esc(L.v), rows(['android', 'win', 'mac'].map((k) => [PL[k], L[k]]).sort((x, y) => y[1] - x[1])), fmt(L.android + L.win + L.mac) + ' ' + word(L.android + L.win + L.mac, 'загрузка', 'загрузки', 'загрузок')) : '') + card('Последние версии', rows(dls.vers.slice(0, 6).map((x) => [x.v, x.android + x.win + x.mac]))) + (up && up.length ? card('Обновились сами', rows(from(up)), 'за 30 дней') : '');
  },
  link() {
    const d = data[range], s = d && d.site; if (!s) return seg('r', R3, range) + wait(); const pc = (a, b) => (b ? Math.min(999, Math.round(100 * a / b)) + ' %' : null);
    return seg('r', R3, range) + hero({ day: 'Открыли сайт сегодня', week: 'Открыли сайт за неделю', month: 'Открыли сайт за месяц' }[range], fmt(s.open), diff(s.open, s.prev)) + card('Путь человека', rows([['Открыли сайт', s.open], ['Нажали «Скачать»', s.get, pc(s.get, s.open)], ['Запустили «Пульс»', s.start, pc(s.start, s.get)], ['Вошли в аккаунт', s.login, pc(s.login, s.start)]])) + list('Откуда пришли', from(s.src, SRC), 'Пока никто не приходил') + list('Ссылки из постов', from(s.link), 'Сделайте ссылку ниже и вставьте её в пост')
      + card('Новая ссылка', '<p class="no">Название латиницей, например post-studio. По нему вы узнаете пост в списке.</p><div class="f"><input id="tag" maxlength="24" placeholder="post-studio" autocapitalize="none" autocomplete="off" spellcheck="false"><button class="b" data-do="link">Копировать</button></div>');
  },
  work() {
    const log = get('log', []), ok = log.filter((x) => x[1]).length, d = data[range] || data.week, down = log.length && !log[log.length - 1][1], u = log.length ? Math.floor(1000 * ok / log.length) / 10 : 0, ms = log.filter((x) => x[1]).slice(-24).map((x) => x[2]), fail = [...log].reverse().find((x) => !x[1]), nt = [['down', 'Сервер не отвечает', 1], ['rec', 'Новый рекорд онлайна', 1], ['err', 'Много ошибок подряд', 1], ['sum', 'Итоги дня в 21:00', 0]];
    return (log.length ? hero(`<span class="live${down || err ? '' : ' g'}"></span>${down || err ? 'Сервер не отвечает' : 'Всё работает'}`, String(u).replace('.', ',') + '<s>%</s>', fail ? 'Последний сбой ' + date(fail[0]) + ' в ' + time(fail[0]) : 'За последние 7 дней сбоев не было') : hero(`<span class="live${err ? '' : ' g'}"></span>${err ? 'Сервер не отвечает' : 'Сервер отвечает'}`, ping ? fmt(ping) + '<s>мс</s>' : '', 'Проверяю каждые 15 минут, история появится здесь'))
      + card('Сервер', (ms.length > 2 ? chart(ms, 84) : '') + `<div class="kv"${ms.length > 2 ? '' : ' style="margin-top:0"'}><span>Ответ сейчас</span><b>${ping ? fmt(ping) + ' мс' : 'нет'}</b></div><div class="kv"><span>Проверок за 7 дней</span><b>${fmt(log.length)}</b></div>`) + list('Ошибки за сегодня', from(d && d.err, ERR), 'Сегодня ошибок не было')
      + card('Уведомления', nt.map(([k, t, on]) => { const v = N.get('n.' + k); return `<button class="kv t ${(v ? v === '1' : on) ? 'on' : ''}" data-n="${k}"><span>${t}</span><q></q></button>`; }).join('')) + card('Доступ', '<p class="no">Код хранится только на этом телефоне.</p><div class="f"><button class="b q" data-do="out">Сменить код</button></div>');
  },
};
const wait = () => card(err ? 'Нет данных' : 'Загружаю', no(err || 'Обычно это занимает пару секунд'));

// ---------- рисование ----------
function draw(anim) {
  const code = N.get('code'); document.body.classList.toggle('lock', !code); const m = $('main');
  if (!code) { if (!$('#code')) m.innerHTML = `<svg class="mk" viewBox="23 23 100 100" fill="#FF6B81"><path d="${MARK}"/></svg><div class="t">Введите код</div><p class="no">Его показывает файл deploy-online, когда обновляет сервер. Он же лежит рядом в stats-code.txt.</p><input id="code" maxlength="24" placeholder="Код доступа" autocomplete="off" autocapitalize="characters" spellcheck="false"><button class="b" data-do="in">Войти</button><p class="er"></p>`; return; }
  if (document.activeElement && document.activeElement.id === 'tag' && !anim) return;   // не сбиваем ввод
  const y = m.scrollTop; $('h1').textContent = TABS.find((t) => t[0] === tab)[1]; m.classList.toggle('in', !!anim); m.innerHTML = V[tab](); m.scrollTop = anim === 'tab' ? 0 : y; nav(); ago();
}
const nav = () => { $('nav').innerHTML = TABS.map(([k, t, i]) => `<button data-t="${k}" class="${k === tab ? 'on' : ''}">${i}${t}</button>`).join(''); };
const ago = () => { const s = (Date.now() - at) / 1000; $('.ago').textContent = busy ? 'Обновляю' : err ? 'Нет связи' : !at ? '' : s < 60 ? 'Обновлено сейчас' : s < 3600 ? 'Обновлено ' + Math.floor(s / 60) + ' мин назад' : 'Обновлено в ' + time(at); };
let tt = 0; const toast = (t) => { const e = $('.toast'); e.textContent = t; e.classList.add('on'); clearTimeout(tt); tt = setTimeout(() => e.classList.remove('on'), 2200); };

// ---------- данные ----------
async function ask(path, code, o) {
  const t = performance.now(); let r; try { r = await fetch(SRV + path, { ...o, headers: { authorization: 'Bearer ' + (code || N.get('code')) }, cache: 'no-store', signal: AbortSignal.timeout(15000) }); } catch { ping = 0; throw new Error('Сервер не отвечает или нет интернета'); }
  ping = performance.now() - t; const v = await r.json().catch(() => null); if (r.ok && v) return v;
  const e = new Error(r.status === 404 ? 'Сервер ещё не обновлён: запустите deploy-online' : (v && v.error) || 'Сервер ответил ошибкой ' + r.status); e.code = r.status; throw e;
}
async function github() {
  if (dls && Date.now() - dls.at < 30 * 60000) return; const o = { at: Date.now(), win: 0, mac: 0, android: 0, vers: [] };
  for (let p = 1; p < 11; p++) {
    const r = await fetch(GH + p, { signal: AbortSignal.timeout(30000) }); if (!r.ok) return; const L = await r.json();
    for (const x of L) { if (!/^v\d/.test(x.tag_name)) continue; const v = { v: x.tag_name.slice(1), win: 0, mac: 0, android: 0 }; for (const a of x.assets) { const k = /\.exe$/.test(a.name) ? 'win' : /\.dmg$/.test(a.name) ? 'mac' : /\.apk$/.test(a.name) ? 'android' : ''; if (k) { v[k] += a.download_count; o[k] += a.download_count; } } o.vers.push(v); }
    if (L.length < 100) break;
  }
  if (!o.vers.length) return; const num = (v) => v.split('.').reduce((s, x) => s * 1e4 + +x, 0); o.vers.sort((a, b) => num(b.v) - num(a.v)); o.vers = o.vers.slice(0, 12); dls = o; put('dls', o);
  ask('/st/dl', '', { method: 'POST', body: JSON.stringify({ win: o.win, mac: o.mac, android: o.android }) }).catch(() => {});
}
async function load() {
  if (busy || !N.get('code')) return; busy = true; ago(); const need = tab === 'dl' && dr !== 'all' ? dr : range;
  await Promise.all([ask('/st/data?r=' + need).then((v) => { data[need] = v; if (need !== range && data[range]) data[range].now = v.now; put('data', data); at = Date.now(); N.set('at', String(at)); err = ''; }, (e) => { err = e.message; if (e.code === 401) { N.set('code', ''); } }), github().catch(() => {})]);
  busy = false; draw(); if (!N.get('code') && $('.er')) $('.er').textContent = err;
}
window.wake = () => { if (Date.now() - at > 5000) load(); }; window.back = () => { if (tab === 'now' || !N.get('code')) return false; tab = 'now'; draw('tab'); return true; };

// ---------- нажатия ----------
document.addEventListener('click', async (e) => {
  const b = e.target.closest('button'); if (!b) return; const d = b.dataset; if (Object.keys(d).length) N.tick();
  if (b.className === 'ago') return load();
  if (d.t) { if (d.t === tab) return $('main').scrollTo({ top: 0, behavior: 'smooth' }); tab = d.t; draw('tab'); if (tab === 'dl' && dr !== 'all' && !data[dr]) load(); return; }
  if (d.r) { range = d.r; N.set('range', range); draw('r'); return load(); }
  if (d.dr) { dr = d.dr; N.set('dr', dr); draw('r'); if (dr !== 'all') load(); return; }
  if (d.n) { const on = !b.classList.contains('on'); b.classList.toggle('on', on); N.set('n.' + d.n, on ? '1' : '0'); if (on) N.ask(); return; }
  if (d.do === 'out') { N.set('code', ''); N.set('data', ''); data = {}; err = ''; return draw(); }
  if (d.do === 'link') { const i = $('#tag'), t = i.value.trim().toLowerCase().replace(/[^a-z0-9-]+/g, '-').replace(/^-+|-+$/g, ''); if (!t) { toast('Нужны латинские буквы или цифры'); return i.focus(); } N.copy('https://pulsmusic.ru/?from=' + t); i.value = t; i.blur(); return toast('Ссылка скопирована'); }
  if (d.do === 'in') {
    const v = $('#code').value.replace(/\s/g, '').toUpperCase(), er = $('.er'); if (!/^[0-9A-F]{8,24}$/.test(v)) { er.textContent = v ? 'В коде только цифры и латинские буквы от A до F' : 'Введите код'; return; } b.disabled = true; b.textContent = 'Проверяю'; er.textContent = '';
    try { data = { [range]: await ask('/st/data?r=' + range, v) }; N.set('code', v); put('data', data); at = Date.now(); N.set('at', String(at)); err = ''; tab = 'now'; draw('tab'); N.ask(); load(); } catch (x) { er.textContent = x.message; b.disabled = false; b.textContent = 'Войти'; }
  }
});
document.addEventListener('keydown', (e) => { if (e.key === 'Enter' && e.target.id === 'code') $('[data-do=in]').click(); if (e.key === 'Enter' && e.target.id === 'tag') $('[data-do=link]').click(); });
draw('tab'); load(); setInterval(() => { if (document.hidden) return; if (Date.now() - at > 30000) load(); else ago(); }, 10000);
