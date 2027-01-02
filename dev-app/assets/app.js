'use strict';
// «Пульс Developer»: статистика и обновление сервера. Ключей здесь нет: они в MainActivity / Safe.
const SRV = 'https://pulse-online.pulsmusic.workers.dev', GH = 'https://api.github.com/repos/oqelon/pulsmusic.develop/releases?per_page=100&page=';
// ключ только на код серверов и чтение списка аккаунтов — права уже выбраны в ссылке (developers.cloudflare.com, account-owned-token-template)
const CFT = 'https://dash.cloudflare.com/profile/api-tokens?permissionGroupKeys=' + encodeURIComponent(JSON.stringify([{ key: 'workers_scripts', type: 'edit' }, { key: 'account_settings', type: 'read' }])) + '&accountId=*&zoneId=all&name=' + encodeURIComponent('Pulse Developer');
const $ = (s) => document.querySelector(s), mem = {}, N = window.N || { get: (k) => mem[k] || '', set: (k, v) => { mem[k] = v; }, tick() {}, ask() {}, copy() {}, has: () => false, check() {}, open() {} };
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => '&#' + c.charCodeAt(0) + ';'), fmt = (n) => String(Math.round(n)).replace(/\B(?=(\d{3})+$)/g, '\u00a0');
const get = (k, d) => { try { return JSON.parse(N.get(k)) || d; } catch { return d; } }, put = (k, v) => N.set(k, JSON.stringify(v)), TZ = 'Europe/Moscow';
const time = (t) => new Date(t).toLocaleTimeString('ru', { hour: '2-digit', minute: '2-digit', timeZone: TZ }), date = (t) => new Date(t).toLocaleDateString('ru', { day: 'numeric', month: 'long', timeZone: TZ });
const word = (n, a, b, c) => { n = Math.abs(n) % 100; const k = n % 10; return n > 10 && n < 20 ? c : k === 1 ? a : k > 1 && k < 5 ? b : c; }, pct = (v) => v + '\u00a0%';
const ic = (k, s = 28) => `<svg width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${IC[k]}</svg>`;
const MARK = '<i><svg viewBox="23 23 100 100" width="72" height="72" fill="#fff"><path d="M71.5 23C71.5 49.7858 49.7858 71.5 23 71.5V74.5H71.5V123H74.5C74.5 96.2142 96.2142 74.5 123 74.5V71.5H74.5V23H71.5Z"/></svg></i>';
const PL = { android: 'Android', win: 'Windows', mac: 'Mac', web: 'Веб' }, SCR = { pulse: 'Мой пульс', search: 'Поиск', likes: 'Любимое', lyrics: 'Тексты песен', studio: 'Studio', friends: 'Друзья', library: 'Медиатека', dna: 'DNA', profile: 'Профиль' }, SRC = { tg: 'Telegram', gh: 'GitHub', find: 'Поиск', direct: 'Напрямую', other: 'Остальное' }, ERR = { track: 'Не загрузился трек', net: 'Нет сети', login: 'Вход не удался', ui: 'Ошибка интерфейса' };
const TABS = [['home', 'home', 'Главная'], ['users', 'users', 'Люди'], ['dl', 'download', 'Загрузки'], ['srv', 'server', 'Сервер']];
let tab = 'home', range = N.get('range') || 'week', dr = N.get('dr') || 'all', data = get('data', {}), dls = get('dls', null), err = '', at = +N.get('at') || 0, ping = 0, live = N.get('live'), up = false, busy = false, hold = 0;   // hold: после выкладки узлы Cloudflare какое-то время отвечают прошлой версией
let upd = get('upd', null), cfs = { step: '', err: '', ok: '' }, sure = '';

// ---------- плитки ----------
const tile = (c, body, go) => (go ? `<button class="t ${c}" data-go="${go}">${body}</button>` : `<section class="t ${c}">${body}</section>`);
const sm = (c, icon, n, b, e, go) => tile(c, ic(icon) + `<span><span class="n">${n}</span><b>${b}</b>${e ? `<em>${e}</em>` : ''}</span>`, go), num = (n, b, e) => tile('a', `<span><span class="n">${n}</span><b>${b}</b>${e ? `<em>${e}</em>` : ''}</span>`);
const g = (...x) => `<div class="g">${x.join('')}</div>`, H = (t) => `<h1>${t}</h1>`;
const rows = (h, L, empty, r) => tile('w a', `<div class="top"><b>${h}</b>${r ? `<em>${r}</em>` : ''}</div>` + (L.length ? `<div class="l">${L.map(([a, n, x]) => `<div><span>${esc(a)}</span><u>${typeof n === 'number' ? fmt(n) : n}</u>${x != null ? `<s>${x}</s>` : ''}</div>`).join('')}</div>` : `<p class="p">${empty}</p>`));
const seg = (k, L, v) => `<div class="seg">${L.map(([i, t]) => `<button data-${k}="${i}" class="${v === i ? 'on' : ''}">${t}</button>`).join('')}</div>`, R3 = [['day', 'День'], ['week', 'Неделя'], ['month', 'Месяц']], AGO = { day: 'ко вчера', week: 'к прошлой неделе', month: 'к прошлому месяцу' };
const diff = (n, p) => { if (!p) return 'Сравнить пока не с чем'; const d = Math.round(100 * (n - p) / p); return d ? (d > 0 ? '+' : '−') + pct(Math.abs(d)) + ' ' + AGO[range] : 'Как ' + { day: 'вчера', week: 'на прошлой неделе', month: 'в прошлом месяце' }[range]; };
const map = (o, names) => Object.entries(o || {}).map(([k, n]) => [names ? names[k] || k : k, n]).sort((a, b) => b[1] - a[1]), from = (L, names) => (L || []).map((x) => [names ? names[x.k] || x.k : x.k, x.n]);
const wait = () => g(tile('w a', `<b>${err ? 'Нет данных' : 'Загружаю'}</b><p class="p">${esc(err || 'Обычно это занимает пару секунд')}</p>`)), cur = () => data[range] || data.week || data.day || data.month;
const fresh = () => upd && upd.v && upd.v !== live;

// ---------- экраны ----------
const srvTile = (go) => { const bad = !up && at && err, w = up ? 'Сервер работает' : bad ? 'Сервер не отвечает' : 'Проверяю сервер', s = [ping && up ? 'Ответ ' + fmt(ping) + ' мс' : '', live ? 'версия ' + live : ''].filter(Boolean).join(', '); return tile('w ' + (bad ? 'red' : 'grn'), ic(bad ? 'warn' : 'server') + `<span><b>${w}</b><em>${esc(bad ? err : s || 'Секунду')}</em></span>`, go); };
const V = {
  home() {
    const d = cur(), n = d && d.now; if (!n) return H('Developer') + wait() + g(srvTile('srv')); const w = data.week || d, u = w.users, s = w.site, e = from(d.err, ERR).reduce((a, x) => a + x[1], 0), t = fmt(n.n);
    return H('Developer') + g(
      `<button class="t hero" data-go="now"><img src="mesh.webp" alt=""><video src="mesh.mp4" muted loop playsinline></video><span class="r"><span><span class="n${t.length > 3 ? ' m' : ''}">${t}</span><b>Сейчас в Пульсе</b><em>${n.rec ? `Рекорд сегодня ${n.rec.n}, в ${time(n.rec.t)}` : 'Сегодня ещё никто не заходил'}</em></span>${MARK}</span></button>`,
      fresh() ? tile('w acc', ic('rotate') + `<span><b>Обновление сервера ${esc(upd.v)}</b><em>Откройте, чтобы выложить</em></span>`, 'srv') : '',
      sm('ink', 'users', fmt(u.n), { 1: 'За день', 7: 'За неделю', 30: 'За месяц' }[w.r] || 'Люди', `${fmt(u.fresh)} ${word(u.fresh, 'новый', 'новых', 'новых')}`, 'users'),
      sm(fresh() ? '' : 'acc', 'download', dls ? fmt(dls.win + dls.mac + dls.android) : '—', 'Загрузки', dls && dls.vers[0] ? 'Последняя ' + esc(dls.vers[0].v) : 'Считаю', 'dl'),
      srvTile('srv'),
      sm('', 'link', fmt(s.open), 'Переходы', 'Открыли сайт', 'link'), sm('', 'warn', fmt(e), 'Ошибки', e ? 'За сегодня' : 'Сегодня чисто', 'errs'),
      tile('', ic('bell') + '<span><b>Уведомления</b><em>О чём сообщать</em></span>', 'note'), tile('', ic('key') + '<span><b>Доступ</b><em>Коды и ключи</em></span>', 'acc'));
  },
  now() {
    const d = cur(), n = d && d.now; if (!n) return H('Сейчас') + wait(); const v = map(n.v).filter((x) => x[0] !== '?'), last = v.slice(4).reduce((s, x) => s + x[1], 0), T = d.today || [], k = T.findLastIndex((x) => x != null), H24 = []; for (let i = 0; i <= Math.floor(Math.max(k, 0) / 4); i++) H24.push([i * 2, Math.max(0, ...T.slice(i * 4, i * 4 + 4).map((x) => x || 0))]); const m = Math.max(1, ...H24.map((x) => x[1]));
    return H('Сейчас') + g(num(fmt(n.n), 'В сети', n.rec ? 'Рекорд ' + n.rec.n : ''), num(fmt(n.play), 'Слушают', 'из ' + fmt(n.n)),
      H24.length > 1 ? tile('w acc', `<b>Онлайн за сегодня</b><div class="c">${H24.map(([h, x], i, a) => `<div class="${i === a.length - 1 ? 'on' : ''}"><small>${x || ''}</small><i style="height:${Math.round(86 * x / m)}px"></i><small>${String(h).padStart(2, '0')}</small></div>`).join('')}</div>`) : '',
      rows('Платформы', [...map(n.pl, PL), ...(n.old ? [['До версии 0.90', n.old]] : [])], 'Сейчас никого нет'), rows('Версии', [...v.slice(0, 4), ...(last ? [['Старше', last]] : [])], 'Сейчас никого нет'), tile('w', ic('server') + `<span><b>${n.st ? fmt(n.st) + ' в Пульс Studio' : 'В Пульс Studio никого'}</b><em>На компьютерах</em></span>`));
  },
  users() {
    const d = data[range], u = d && d.users; if (!u) return H('Люди') + seg('r', R3, range) + wait(); const m = Math.max(1, ...u.days.map((x) => x.n)), z = u.days.length > 7, wd = (t) => new Date(t + 36e5).toLocaleDateString('ru', { weekday: 'short', timeZone: TZ }), back = Math.max(0, u.n - u.fresh), k = u.keep || [], K = [['На следующий день', 0], ['Через неделю', 1], ['Через месяц', 2]].filter(([, i]) => k[i] && k[i].of >= 5).map(([t, i]) => [t, pct(Math.round(100 * k[i].n / k[i].of))]);
    return H('Люди') + seg('r', R3, range) + g(tile('w acc', `<span><span class="n" style="font-size:72px;line-height:70px">${fmt(u.n)}</span><b>${{ day: 'Заходили сегодня', week: 'Заходили за неделю', month: 'Заходили за месяц' }[range]}</b><em>${diff(u.n, u.prev)}</em></span>${u.days.some((x) => x.n) ? `<div class="c${z ? ' z' : ''}">${u.days.map((x, i, a) => `<div class="${i === a.length - 1 ? 'on' : ''}">${z ? '' : `<small>${x.n || ''}</small>`}<i style="height:${Math.round((z ? 118 : 92) * x.n / m)}px"></i><small>${z ? (i % 7 === 1 ? new Date(x.t + 36e5).getDate() : '') : wd(x.t)}</small></div>`).join('')}</div>` : ''}`),
      sm('ink', 'users', fmt(u.fresh), 'Новые', u.freshPrev ? 'Раньше ' + fmt(u.freshPrev) : 'Впервые открыли'), sm('grn', 'rotate', fmt(back), 'Вернулись', u.n ? pct(Math.round(100 * back / u.n)) + ' всех' : 'Пока никого'),
      rows('Остаются после установки', K, 'Появится, когда после первых пяти установок пройдёт день'), rows('Что открывают', from(u.used, SCR), 'Пока нет данных'));
  },
  dl() {
    const S = [['week', 'Неделя'], ['month', 'Месяц'], ['all', 'Всё время']]; if (!dls) return H('Загрузки') + seg('dr', S, dr) + wait(); const d = data[dr === 'all' ? range : dr], b = dr !== 'all' && d && d.dl.base, real = b && Date.now() - b.t > 864e5, P = (k) => (real ? Math.max(0, dls[k] - b[k]) : dls[k]), sum = P('android') + P('win') + P('mac'), L = dls.vers[0], us = d && d.dl.upd, no = dr !== 'all' && !real;
    return H('Загрузки') + seg('dr', S, dr) + g(no ? tile('w a', '<b>Счёт только начался</b><p class="p">Первые числа за период появятся завтра. Пока смотрите «Всё время»</p>') : tile('w ink', ic('download') + `<span><span class="n" style="font-size:72px;line-height:70px">${fmt(sum)}</span><b>Скачали Пульс</b><em>${dr === 'all' ? 'Все версии, по данным GitHub' : 'С ' + date(b.t)}</em></span>`) + sm('grn', 'phone', fmt(P('android')), 'Android') + tile('acc', ic('download') + `<span><span class="n">${fmt(P('win') + P('mac'))}</span><b>Компьютер</b><em>Win ${fmt(P('win'))}, Mac ${fmt(P('mac'))}</em></span>`),
      L ? rows('Версия ' + esc(L.v), [['Android', L.android], ['Windows', L.win], ['Mac', L.mac]].sort((x, y) => y[1] - x[1]), '') : '', rows('Последние версии', dls.vers.slice(0, 6).map((x) => [x.v, x.android + x.win + x.mac]), ''), rows('Обновились сами', from(us), 'За 30 дней пока никто', us && us.length ? 'за 30 дней' : ''));
  },
  link() {
    const d = data[range], s = d && d.site; if (!s) return H('Переходы') + seg('r', R3, range) + wait(); const pc = (a, b) => (b ? pct(Math.min(999, Math.round(100 * a / b))) : '');
    return H('Переходы') + seg('r', R3, range) + g(tile('w acc', ic('link') + `<span><span class="n" style="font-size:72px;line-height:70px">${fmt(s.open)}</span><b>${{ day: 'Открыли сайт сегодня', week: 'Открыли сайт за неделю', month: 'Открыли сайт за месяц' }[range]}</b><em>${diff(s.open, s.prev)}</em></span>`), rows('Путь человека', [['Открыли сайт', s.open, ''], ['Нажали «Скачать»', s.get, pc(s.get, s.open)], ['Запустили Пульс', s.start, pc(s.start, s.get)], ['Вошли в аккаунт', s.login, pc(s.login, s.start)]], ''), rows('Откуда пришли', from(s.src, SRC), 'Пока никто не приходил'), rows('Ссылки из постов', from(s.link), 'Создайте ссылку ниже и вставьте её в пост'),
      tile('w a', '<b>Новая ссылка</b><p class="p">Название латиницей, например post-studio. По нему вы узнаете пост в списке</p><div class="f"><input id="tag" maxlength="24" placeholder="post-studio" autocapitalize="none" autocomplete="off" spellcheck="false"><button class="b" data-do="link">' + ic('copy', 22) + 'Скопировать ссылку</button></div>'));
  },
  errs() { const d = cur(), L = from(d && d.err, ERR), n = L.reduce((a, x) => a + x[1], 0); return H('Ошибки') + (d ? g(tile('w ' + (n ? 'red' : 'grn'), ic(n ? 'warn' : 'check') + `<span>${n ? `<span class="n" style="font-size:72px;line-height:70px">${fmt(n)}</span>` : ''}<b>${n ? 'За сегодня' : 'Сегодня ошибок не было'}</b><em>Считаются у всех, кто открывал Пульс</em></span>`), L.length ? rows('Какие', L, '') : '') : wait()); },
  srv() {
    const log = get('log', []), ok = log.filter((x) => x[1]), pr = log.length ? Math.floor(1000 * ok.length / log.length) / 10 : null, fail = [...log].reverse().find((x) => !x[1]), has = N.has(), vs = get('vers', []);
    const STEP = [['check', 'Проверяю Cloudflare'], ['load', 'Загружаю код'], ['wait', 'Жду ответа сервера']], si = STEP.findIndex((x) => x[0] === cfs.step);
    const act = cfs.step ? tile('w acc', `<b>${cfs.step === 'undo' ? 'Возвращаю прошлую версию' : cfs.back ? 'Возвращаю версию' : 'Обновляю до ' + esc(upd ? upd.v : '')}</b><div class="st">${STEP.filter((x) => !cfs.back || x[0] !== 'check').map(([k, t]) => { const i = STEP.findIndex((x) => x[0] === k), c = cfs.step === 'undo' ? 'ok' : i < si ? 'ok' : i === si ? 'on' : ''; return `<div class="${c}"><i>${c === 'ok' ? ic('check', 18) : ''}</i>${t}</div>`; }).join('')}${cfs.step === 'undo' ? '<div class="on"><i></i>Возвращаю прошлую</div>' : ''}</div><p class="p">Не закрывайте приложение, это до минуты</p>`)
      : fresh() ? tile('w acc', `<div class="top">${ic('rotate')}<em>${upd.at ? date(upd.at) : ''}</em></div><span><b style="font-size:26px;line-height:30px">Обновление ${esc(upd.v)}</b></span><ul class="ul">${(upd.notes || []).map((x) => `<li>${esc(x)}</li>`).join('')}</ul>${has ? '<button class="b" data-do="deploy">Обновить сервер</button>' : '<button class="b" data-go="cf">Подключить Cloudflare</button>'}`)
      : tile('w a', `<div class="top"><span><b>${live ? 'Стоит последняя версия' : 'Обновлений пока нет'}</b><em>${live ? 'Сервер ' + esc(live) : 'Сообщу, когда появятся'}</em></span><button class="b q s" data-do="check">Проверить</button></div>`);
    return H('Сервер') + g(srvTile(), cfs.err ? tile('w red a', ic('warn') + `<span><b>Не получилось</b><em>${esc(cfs.err)}</em></span>`) : cfs.ok ? tile('w ink a', ic('check') + `<span><b>${esc(cfs.ok)}</b><em>Аккаунты и переписка на месте</em></span>`) : '', act,
      num(pr == null ? '—' : String(pr).replace('.', ',') + '<small>%</small>', 'Без сбоев', pr == null ? 'Посчитаю через 15 минут' : 'За 7 дней'), num(ping && up ? fmt(ping) + '<small>мс</small>' : '—', 'Ответ', fail ? 'Сбой был ' + date(fail[0]) : 'Сбоев не было'),
      has ? tile('w a', `<div class="top"><b>Прошлые версии</b>${vs.length ? '' : '<button class="b q s" data-do="list">Показать</button>'}</div>${vs.length ? `<div class="l">${vs.slice(0, 6).map((x, i) => `<div style="min-height:60px"><span>${esc(x.note && /^Версия/.test(x.note) ? x.note : 'Выкладка')}<small>${date(x.at)}, ${time(x.at)}</small></span>${i ? `<button class="b ${sure === x.id ? '' : 'q'} s" data-back="${esc(x.id)}">${sure === x.id ? 'Точно вернуть' : 'Вернуть'}</button>` : '<s style="width:auto">Сейчас</s>'}</div>`).join('')}</div>` : '<p class="p">Отсюда можно вернуть любую из них</p>'}`) : tile('w', ic('key') + '<span><b>Подключить Cloudflare</b><em>Один раз, чтобы обновлять сервер с телефона</em></span>', 'cf'));
  },
  cf() {
    return H('Ключ Cloudflare') + g(tile('w acc', ic('key') + '<span><b>Права уже выбраны</b><em>Ключ сможет менять только код серверов. Откроется страница Cloudflare: войдите в тот же аккаунт, что и на компьютере</em></span><button class="b" data-do="cfopen">Открыть Cloudflare</button>'),
      tile('w a', '<b>Что нажать</b><ul class="ul"><li>Внизу страницы «Continue to summary»</li><li>Затем «Create Token»</li><li>Скопируйте ключ кнопкой «Copy» и вернитесь сюда</li></ul>'),
      tile('w a', `<b>Вставьте ключ</b><div class="f"><input id="tok" type="password" maxlength="200" placeholder="Ключ Cloudflare" autocomplete="off" autocapitalize="none" spellcheck="false"><p class="er">${esc(cfs.err)}</p><button class="b" data-do="cfin" ${cfs.step ? 'disabled' : ''}>${cfs.step ? 'Проверяю' : 'Сохранить'}</button></div><p class="p">Хранится зашифрованным только на этом телефоне. Открывается отпечатком или кодом</p>`));
  },
  note() { const L = [['upd', 'Обновление сервера', 'Когда готова новая версия', 1], ['down', 'Сервер не отвечает', 'Две проверки подряд', 1], ['rec', 'Рекорд онлайна', 'Когда в сети больше, чем раньше', 1], ['err', 'Много ошибок', 'Больше двадцати за 15 минут', 1], ['sum', 'Итоги дня', 'Каждый вечер в 21:00', 0]]; return H('Уведомления') + g(tile('w a', `<div class="l" style="margin:-6px 0">${L.map(([k, t, e, on]) => { const v = N.get('n.' + k); return `<button style="min-height:64px" role="switch" data-n="${k}" class="${(v ? v === '1' : on) ? 'on' : ''}"><span>${t}<small>${e}</small></span><i class="sw"></i></button>`; }).join('')}</div>`)); },
  acc() {
    const has = N.has(); return H('Доступ') + g(tile('w', ic('lock') + '<span><b>Всё хранится на телефоне</b><em>Ни кодов, ни ключей больше нигде нет</em></span>'),
      tile('w a', `<b>Код статистики</b><p class="p">По нему сервер отдаёт цифры${has ? '. Можно создать новый, прежний перестанет действовать' : ''}</p><div class="f">${has ? `<button class="b q" data-do="code" ${cfs.step ? 'disabled' : ''}>${cfs.step === 'code' ? 'Создаю' : 'Создать новый код'}</button>` : ''}<button class="b q" data-do="out">Ввести другой код</button></div>`),
      has ? tile('w a', '<b>Cloudflare подключён</b><p class="p">Если телефон потеряется, удалите ключ «Pulse Developer» на сайте Cloudflare</p><button class="b q" data-do="forget">' + (sure === 'forget' ? 'Точно отключить' : 'Отключить') + '</button>') : tile('w acc', ic('key') + '<span><b>Подключить Cloudflare</b><em>Чтобы обновлять сервер с телефона</em></span>', 'cf'));
  },
  lock() {
    const has = N.has(); return H('Пульс Developer') + g(`<section class="t hero" style="min-height:190px"><img src="mesh.webp" alt=""><video src="mesh.mp4" muted loop playsinline></video><span class="r"><span><b style="font-size:24px;line-height:28px">Статистика и сервер</b><em>Всё для разработчика в одном месте</em></span>${MARK}</span></section>`,
      tile('w a', `<b>Код статистики</b><p class="p">Тот же, что в «Пульс Статистике». На компьютере он лежит в файле stats-code.txt</p><div class="f"><input id="code" maxlength="32" placeholder="Код доступа" autocomplete="off" autocapitalize="characters" spellcheck="false"><p class="er">${esc(err)}</p><button class="b" data-do="in">Войти</button></div>`),
      has ? tile('w acc', ic('key') + `<span><b>${cfs.step === 'code' ? 'Создаю код' : 'Создать новый код'}</b><em>${esc(cfs.err || 'Cloudflare подключён. «Пульс Статистика» попросит войти заново')}</em></span><button class="b" data-do="code" ${cfs.step ? 'disabled' : ''}>Создать и войти</button>`) : tile('w acc', ic('key') + '<span><b>Кода нет под рукой</b><em>Подключите Cloudflare, и приложение создаст его само</em></span>', 'cf'));
  },
};
const ROOT = ['home', 'users', 'dl', 'srv'], UP = { now: 'home', link: 'home', errs: 'home', note: 'home', acc: 'home', cf: 'srv' }; let prev = [];

// ---------- рисование ----------
function draw(anim) {
  const code = N.get('code'), v = !code && tab !== 'cf' ? 'lock' : tab, m = $('main'), a = document.activeElement; if (!anim && a && a.tagName === 'INPUT') { const e = $('.er'); if (e && cfs.err) e.textContent = cfs.err; return; }
  document.body.classList.toggle('lock', !code); const y = m.scrollTop, play = $('.hero video'); m.className = (v !== 'lock' && !ROOT.includes(v) ? 'sub' : '') + (anim ? ' in' : ''); const old = !anim && play && v === m.dataset.v ? play : null; m.innerHTML = V[v](); m.dataset.v = v; m.scrollTop = anim === 'tab' ? 0 : y;
  const nv = $('.hero video'); if (nv && old) nv.replaceWith(old); const vv = $('.hero video'); if (vv) { vv.muted = true; vv.onplaying = () => vv.classList.add('on'); if (!matchMedia('(prefers-reduced-motion: reduce)').matches) { const p = vv.play(); if (p) p.catch(() => {}); } }
  $('nav').innerHTML = TABS.map(([k, i, t]) => `<button data-t="${k}" aria-label="${t}" class="${k === tab || UP[tab] === k ? 'on' : ''}">${ic(i)}${k === 'srv' && fresh() ? '<q></q>' : ''}</button>`).join('');
}
const open = (t) => { if (t === tab) return $('main').scrollTo({ top: 0, behavior: 'smooth' }); if (ROOT.includes(t)) prev = t === 'home' ? [] : ['home']; else prev.push(tab); if (cfs.ok || !cfs.step) { cfs.err = ''; cfs.ok = ''; } sure = ''; tab = t; draw('tab'); if (t === 'srv') N.check(); if (t === 'dl' && dr !== 'all' && !data[dr]) load(); };
const goBack = () => { if (tab === 'home' || (!N.get('code') && tab !== 'cf')) return false; const t = prev.pop() || 'home'; tab = t; sure = ''; if (!cfs.step) cfs.err = ''; draw('tab'); return true; };
let tt = 0; const toast = (t) => { const e = $('.toast'); e.textContent = t; e.classList.add('on'); clearTimeout(tt); tt = setTimeout(() => e.classList.remove('on'), 2400); };
window.back = goBack; window.wake = () => { if (Date.now() - at > 5000) load(); N.check(); };

// ---------- ответы от MainActivity ----------
window.cf = (k, v) => {
  if (k === 'step') { cfs.step = v; cfs.err = ''; return draw(); }
  if (k === 'upd') { upd = v || null; put('upd', upd); if (!cfs.step && (tab === 'home' || tab === 'srv')) draw(); if (ask.man) { ask.man = 0; toast(fresh() ? 'Есть обновление ' + upd.v : 'Новых обновлений нет'); } return; }
  if (k === 'upderr') { if (ask.man) { ask.man = 0; toast(v); } return; }
  const b = cfs.back; cfs.step = ''; cfs.back = false; if (k === 'cancel') return draw();
  if (k === 'nokey') { cfs.err = 'Блокировка телефона менялась, и ключ стёрт для защиты. Подключите Cloudflare ещё раз'; return draw(); }
  if (k === 'err') { cfs.err = v; cfs.ok = ''; if (tab === 'cf') { const e = $('.er'); document.activeElement && document.activeElement.blur(); draw(); if ($('.er')) $('.er').textContent = v; } else draw(); return health(); }
  cfs.err = '';
  if (k === 'key') { toast('Cloudflare подключён'); document.activeElement && document.activeElement.blur(); tab = N.get('code') ? 'srv' : 'home'; prev = ['home']; return draw('tab'); }
  if (k === 'done') { live = v; hold = Date.now(); N.set('live', v); cfs.ok = 'Сервер обновлён до ' + v; draw(); $('main').scrollTo({ top: 0, behavior: 'smooth' }); return health(); }
  if (k === 'back') { cfs.ok = 'Прошлая версия возвращена'; draw(); return health(); }
  if (k === 'code') { toast('Новый код создан'); err = ''; tab = 'home'; draw('tab'); N.ask(); return load(); }
  draw();
};

// ---------- данные ----------
async function ask(path, code, o) {
  let r; try { r = await fetch(SRV + path, { ...o, headers: { authorization: 'Bearer ' + (code || N.get('code')) }, cache: 'no-store', signal: AbortSignal.timeout(15000) }); } catch { throw new Error('Нет ответа или интернета'); }
  const v = await r.json().catch(() => null); if (r.ok && v) return v; const e = new Error((v && v.error) || 'Сервер ответил ошибкой ' + r.status); e.code = r.status; throw e;
}
async function health() { const t = performance.now(); try { const r = await fetch(SRV + '/?t=' + Date.now(), { cache: 'no-store', signal: AbortSignal.timeout(12000) }), v = await r.json(); ping = performance.now() - t; up = r.ok && v.ok === true; if (!(Date.now() - hold < 90000)) { live = v.v || ''; N.set('live', live); } if (up) err = ''; } catch { up = false; ping = 0; err = err || 'Нет ответа или интернета'; } draw(); }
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
  if (busy || !N.get('code')) return health(); busy = true; const need = [...new Set(['week', range, tab === 'dl' && dr !== 'all' ? dr : range])];
  await Promise.all([...need.map((q) => ask('/st/data?r=' + q).then((v) => { data[q] = v; at = Date.now(); N.set('at', String(at)); err = ''; }, (e) => { err = e.message; if (e.code === 401) { N.set('code', ''); } })), github().catch(() => {}), health()]);
  const nw = Object.values(data).sort((a, b) => b.at - a.at)[0]; if (nw) for (const k in data) { data[k].now = nw.now; data[k].err = nw.err; } put('data', data); busy = false; draw();
}

// ---------- нажатия ----------
document.addEventListener('click', async (e) => {
  const b = e.target.closest('button'); if (!b) return; const d = b.dataset; N.tick(); if (b.className === 'up') return goBack();
  if (d.t) return open(d.t); if (d.go) return open(d.go);
  if (d.r) { range = d.r; N.set('range', range); draw('r'); return load(); } if (d.dr) { dr = d.dr; N.set('dr', dr); draw('r'); if (dr !== 'all') load(); return; }
  if (d.n) { const on = !b.classList.contains('on'); b.classList.toggle('on', on); N.set('n.' + d.n, on ? '1' : '0'); if (on) N.ask(); return; }
  if (d.back) { if (sure !== d.back) { sure = d.back; return draw(); } sure = ''; cfs = { step: 'load', err: '', ok: '', back: true }; draw(); return N.rollback(d.back); }
  const o = d.do; if (!o) return;
  if (o === 'check') { ask.man = 1; return N.check(); } if (o === 'list') return N.list(); if (o === 'cfopen') return N.open(CFT);
  if (o === 'deploy') { cfs = { step: 'check', err: '', ok: '' }; draw(); return N.deploy(); }
  if (o === 'code') { cfs = { step: 'code', err: '', ok: '' }; draw(); return N.newCode(); }
  if (o === 'forget') { if (sure !== 'forget') { sure = 'forget'; return draw(); } sure = ''; N.forget(); toast('Ключ удалён с телефона'); return draw(); }
  if (o === 'out') { N.set('code', ''); N.set('data', ''); data = {}; err = ''; tab = 'home'; prev = []; return draw('tab'); }
  if (o === 'cfin') { const i = $('#tok'), v = i.value.trim(); if (!v) { $('.er').textContent = 'Сначала вставьте ключ'; return i.focus(); } cfs = { step: 'key', err: '', ok: '' }; i.blur(); b.disabled = true; b.textContent = 'Проверяю'; $('.er').textContent = ''; return N.connect(v); }
  if (o === 'link') { const i = $('#tag'), t = i.value.trim().toLowerCase().replace(/[^a-z0-9-]+/g, '-').replace(/^-+|-+$/g, ''); if (!t) { toast('Нужны латинские буквы или цифры'); return i.focus(); } N.copy('https://pulsmusic.ru/?from=' + t); i.value = t; i.blur(); return toast('Ссылка скопирована'); }
  if (o === 'in') {
    const v = $('#code').value.replace(/\s/g, '').toUpperCase(), er = $('.er'); if (!/^[0-9A-F]{8,32}$/.test(v)) { er.textContent = v ? 'В коде только цифры и латинские буквы от A до F' : 'Введите код'; return; } b.disabled = true; b.textContent = 'Проверяю'; er.textContent = '';
    try { data = { week: await ask('/st/data?r=week', v) }; N.set('code', v); put('data', data); at = Date.now(); N.set('at', String(at)); err = ''; tab = 'home'; document.activeElement.blur(); draw('tab'); N.ask(); load(); } catch (x) { er.textContent = x.message; b.disabled = false; b.textContent = 'Войти'; }
  }
});
document.addEventListener('keydown', (e) => { if (e.key !== 'Enter') return; const k = { code: 'in', tag: 'link', tok: 'cfin' }[e.target.id]; if (k) $(`[data-do=${k}]`).click(); });
$('.up').innerHTML = ic('back', 26); draw('tab'); load(); N.check(); setInterval(() => { if (!document.hidden && !cfs.step && Date.now() - at > 30000) load(); }, 10000);
