// window.pulse для Tauri — то же, что preload.js давал окну в Electron-версии, чтобы интерфейс Пульса работал без
// изменений. Яндекс: тот же yandex.js (PulseYandex, собирается из выпущенного файла с заменой Node-частей, см.
// build.mjs), запросы — через tauri-plugin-http, ссылки на звук — в pulseya:// (Rust).
// Токен: хранится в Связке ключей macOS (команда token_set), при открытии окна программа один раз передаёт его сюда
// (window.__PULSE_TOKEN__) — как preload.js в Electron читал его из зашифрованного хранилища.
(function () {
  'use strict';
  if (window.pulse) return;
  // ——— журнал ошибок окна (для Лаборатории, раздел «Этап 4»): ошибки JS, отклонённые обещания, console.error
  // и «пульс» окна раз в секунду — если окно почернело, а ошибок нет, значит упал сам процесс WebKit.
  var ELOG = 'pulse.tauritest.errors';
  function enote(kind, msg) {
    try {
      var l = JSON.parse(localStorage.getItem(ELOG) || '[]');
      l.push({ at: new Date().toISOString().slice(11, 19), k: kind, m: String(msg || '').replace(/y0_[\w-]+|OAuth [\w-]+/g, '[токен]').slice(0, 1200), page: location.hash || location.pathname });
      while (l.length > 80) l.shift();
      localStorage.setItem(ELOG, JSON.stringify(l));
    } catch (x) {}
  }
  try { enote('start', 'окно открыто, ' + navigator.userAgent); } catch (x) {}
  window.addEventListener('error', function (e) { enote('error', (e.message || '') + ' @ ' + (e.filename || '').split('/').pop() + ':' + e.lineno + ':' + e.colno + (e.error && e.error.stack ? '\n' + e.error.stack : '')); });
  window.addEventListener('unhandledrejection', function (e) { var r = e.reason; enote('promise', (r && (r.stack || r.message)) || r); });
  var cerr = console.error.bind(console);
  console.error = function () { try { enote('console', Array.prototype.map.call(arguments, function (a) { return a && a.stack ? a.stack : typeof a === 'object' ? (function () { try { return JSON.stringify(a); } catch (x) { return String(a); } })() : String(a); }).join(' ')); } catch (x) {} cerr.apply(null, arguments); };
  // ——— журнал плеера (диагностика перемотки, 22.11): каждая перемотка и события звука с точным временем —
  // сколько от команды «перемотать» до «перемотал» (seeked) и до «играет», куда на самом деле встал плеер.
  (function () {
    var MLOG = 'pulse.tauritest.media', buf = [], dirty = false, seen = new WeakSet();
    function mnote(a, ev, extra) {
      var src = String(a.currentSrc || a.src || ''); src = src.replace(/^.*\/\/(s|a)\//, '').slice(0, 10);
      buf.push({ ms: Date.now(), ev: ev, src: src, t: +(+a.currentTime || 0).toFixed(2), x: extra || '' });
      if (buf.length > 300) buf.shift(); dirty = true;
    }
    // 25.12 пишем, только когда появилось новое: раньше весь журнал переписывался каждую секунду, даже без единого события
    setInterval(function () { if (dirty) try { dirty = false; localStorage.setItem(MLOG, JSON.stringify(buf)); } catch (x) {} }, 1000);
    function watch(a) {
      if (seen.has(a)) return; seen.add(a);
      ['seeking', 'seeked', 'waiting', 'playing', 'stalled', 'canplay', 'loadedmetadata', 'error', 'ended'].forEach(function (ev) { a.addEventListener(ev, function () { mnote(a, ev, ev === 'error' && a.error ? 'код ' + a.error.code : ''); }); });
    }
    try {
      var d = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'currentTime');
      Object.defineProperty(HTMLMediaElement.prototype, 'currentTime', { configurable: true, enumerable: d.enumerable, get: d.get,
        set: function (v) { watch(this); mnote(this, 'перемотать', '→ ' + (+v).toFixed(2)); d.set.call(this, v); } });
      var pl = HTMLMediaElement.prototype.play;
      HTMLMediaElement.prototype.play = function () { watch(this); mnote(this, 'play()'); return pl.apply(this, arguments); };
    } catch (x) { enote('media', 'журнал плеера не включился: ' + x); }
  })();
  // запуски окна: если интерфейс перезагрузился сам (а не программу открыли заново), здесь будет видно — как и с какой страницы
  try {
    var nv = (performance.getEntriesByType && performance.getEntriesByType('navigation')[0]) || {};
    var prev = JSON.parse(localStorage.getItem('pulse.tauritest.alive') || 'null');
    var boots = JSON.parse(localStorage.getItem('pulse.tauritest.boots') || '[]');
    boots.push({ at: new Date().toISOString().slice(0, 19).replace('T', ' '), how: nv.type || '?', prevAgo: prev ? Math.round((Date.now() - prev.t) / 1000) : null, prevPage: prev ? prev.title || prev.page : null });
    localStorage.setItem('pulse.tauritest.boots', JSON.stringify(boots.slice(-20)));
  } catch (x) {}
  // картинки, которые не загрузились (обложки): адрес без параметров — для отчёта (первые 30 за запуск)
  (function () { var n = 0; document.addEventListener && document.addEventListener('error', function (e) {
    var t = e && e.target; if (!t || t.tagName !== 'IMG' || n >= 30) return; n++;
    enote('img', 'не загрузилась: ' + String(t.currentSrc || t.src || '').split('?')[0].slice(0, 160));
  }, true); })();
  // 25.12 отметка «окно живо» — для журнала запусков. Была раз в секунду всегда (остаток тестовой сборки 22.11), и в свёрнутом Пульсе тоже;
  // теперь раз в 30 с, пока окно видно, и в момент сворачивания
  var alive = function () { try { localStorage.setItem('pulse.tauritest.alive', JSON.stringify({ t: Date.now(), page: location.hash || location.pathname, nodes: document.body ? document.body.getElementsByTagName('*').length : 0, title: ((document.querySelector('.main .page h1') || {}).textContent || '').slice(0, 60) })); } catch (x) {} };
  setInterval(function () { if (!document.hidden) alive(); }, 30000); alive(); document.addEventListener && document.addEventListener('visibilitychange', alive);

  var T = window.__TAURI__;
  if (!T || !T.core) { console.error('[pulse] нет связи с программой (__TAURI__)'); return; }
  var invoke = T.core.invoke;
  var ya = PulseYandex;
  var MAC = /Mac OS X|Macintosh/.test(navigator.userAgent || '');
  var WIN = /Windows/.test(navigator.userAgent || '');
  // Android-приложение Пульса (то же окно интерфейса, раскладка для телефона — app/mobile.js)
  var ANDROID = /Android/i.test(navigator.userAgent || '');

  // данные прежних тестовых сборок (демо-треки этапов 2–3) — не настоящие, убираем один раз,
  // иначе демо-«токен» из них ушёл бы в Связку ключей. Касается только этой тестовой программы.
  try { if (localStorage.getItem('pulse.tauritest.seeded')) { localStorage.clear(); sessionStorage.clear(); } } catch (e) {}

  // этап 5: перенос данных из Electron-версии (или возврат «как было»). Программа передаёт данные окну при его
  // открытии — до запуска интерфейса, поэтому интерфейс сразу видит перенесённые лайки, плейлисты, историю,
  // статистику и настройки. Каждая запись сверяется после записи; итог — программе (migrate_applied).
  (function () {
    var imp = window.__PULSE_IMPORT__, res = window.__PULSE_RESTORE__;
    try { delete window.__PULSE_IMPORT__; delete window.__PULSE_RESTORE__; } catch (e) { window.__PULSE_IMPORT__ = window.__PULSE_RESTORE__ = undefined; }
    var own = function (k) { return /^pulse\./.test(k) && !/^pulse\.tauritest\./.test(k) && k !== 'pulse.engine' && !/^pulse\.migrate/.test(k); };
    var snap = function () { var o = {}; for (var i = 0; i < localStorage.length; i++) { var k = localStorage.key(i); if (own(k)) o[k] = localStorage.getItem(k); } return o; };
    try {
      if (res && res.ls) {
        Object.keys(snap()).forEach(function (k) { localStorage.removeItem(k); });
        Object.keys(res.ls).forEach(function (k) { if (own(k)) try { localStorage.setItem(k, String(res.ls[k])); } catch (e) {} });
        enote('migrate', 'возврат «как было до переноса»: ' + Object.keys(res.ls).length + ' записей');
        invoke('migrate_restored').catch(function (e) { enote('migrate', 'migrate_restored: ' + e); });
      } else if (imp && imp.ls) {
        var before = JSON.stringify(snap()), n = 0, bad = [];
        Object.keys(imp.ls).forEach(function (k) {
          if (!own(k)) return; var v = String(imp.ls[k]);
          try { localStorage.setItem(k, v); } catch (e) { bad.push(k + ': ' + (e && e.name || e)); return; }
          if (localStorage.getItem(k) !== v) bad.push(k + ': прочиталось не то'); else n++;
        });
        enote('migrate', 'перенос из Electron: записано ' + n + ', ошибок ' + bad.length);
        invoke('migrate_applied', { stamp: String(imp.stamp || ''), before: before, n: n, bad: bad }).catch(function (e) { enote('migrate', 'migrate_applied: ' + e); });
      }
    } catch (e) { enote('migrate', 'перенос: ' + e); }
  })();

  var token0 = typeof window.__PULSE_TOKEN__ === 'string' ? window.__PULSE_TOKEN__ : '';
  // Android: вход в Яндекс идёт в этом же окне — после входа программа открывает интерфейс заново и передаёт
  // токен в адресе (#pulse-token=…). Забираем его и сразу убираем из адреса.
  if (ANDROID) {
    try {
      var hm = /[#&]pulse-token=([\w-]{20,})/.exec(location.hash || '');
      if (hm) token0 = hm[1];
      if (/[#&]pulse-token=none\b/.test(location.hash || '')) token0 = '';   // обновление «по воздуху»: входа нет
      if (/[#&]pulse-(token|login)=/.test(location.hash || '')) {
        if (/pulse-login=fail/.test(location.hash)) setTimeout(function () { try { window.dispatchEvent(new CustomEvent('pulse:msg', { detail: 'Не удалось сохранить вход на телефоне. Попробуйте ещё раз.' })); } catch (e) {} }, 1500);
        history.replaceState(null, '', location.pathname);
      }
    } catch (e) {}
  }
  try { delete window.__PULSE_TOKEN__; } catch (e) { window.__PULSE_TOKEN__ = undefined; }
  try { enote('token', 'при открытии окна: ' + (window.__PULSE_TOKEN_INFO__ || 'нет сведений')); delete window.__PULSE_TOKEN_INFO__; } catch (e) {}

  // Запросы yandex.js → tauri-plugin-http. Плагин сам добавляет заголовок Origin (tauri://localhost) — в Electron
  // (Node.js) его не было, и Яндекс на запрос с чужим Origin может ответить отказом. Пустой Origin плагин убирает
  // (сборка с unsafe-headers) — запрос становится таким же, как из Electron-версии.
  // Журнал последних запросов (без токена, без адресов с параметрами, без тел) — для раздела «Связь с Яндексом» в
  // Лаборатории (тот же адрес окна → тот же localStorage).
  var LOG = 'pulse.tauritest.httplog';
  function note(e) {
    try { var l = JSON.parse(localStorage.getItem(LOG) || '[]'); l.push(e); while (l.length > 60) l.shift(); localStorage.setItem(LOG, JSON.stringify(l)); } catch (x) {}
  }
  function where(u) { try { var x = new URL(u); return x.origin + x.pathname.replace(/\/[0-9a-f]{20,}/gi, '/…'); } catch (e) { return '?'; } }
  function hfetch(u, o) {
    o = o || {};
    var h = {}; var src = o.headers || {};
    Object.keys(src).forEach(function (k) { h[k] = src[k]; });
    h.Origin = '';
    var t0 = Date.now(), e = { at: new Date().toISOString().slice(11, 19), m: o.method || 'GET', u: where(u), auth: !!h.Authorization, sent: Object.keys(h).filter(function (k) { return k !== 'Authorization'; }).join(',') };
    return T.http.fetch(u, Object.assign({}, o, { headers: h })).then(function (r) {
      e.st = r.status; e.ms = Date.now() - t0;
      // для /account/status — узнал ли Яндекс аккаунт (номер не пишем). Ответ читаем ОДИН раз и отдаём yandex.js
      // новый Response с тем же текстом: clone() у ответа плагина в WebKit, похоже, ломал вход («Яндекс не отвечает»).
      if (/\/account\/status$/.test(e.u)) {
        return r.text().then(function (t) {
          try { var d = JSON.parse(t); e.uid = !!(d && d.result && d.result.account && d.result.account.uid); e.keys = Object.keys((d && d.result) || d || {}).slice(0, 8).join(','); if (d && d.error) e.err = String(d.error.name || '') + ' ' + String(d.error.message || '').slice(0, 120); } catch (x) { e.err = 'не JSON: ' + String(t).slice(0, 80); }
          note(e);
          return new Response(t, { status: r.status, statusText: r.statusText, headers: r.headers });
        }, function (x) { e.err = 'ответ не прочитался: ' + String((x && x.message) || x).slice(0, 160); note(e); throw x; });
      }
      // API Яндекса: ответ читаем здесь. Если он не разбирается как JSON (на Android большой ответ «Мне нравится»
      // через плагин приходил нечитаемым — и yandex.js молча считал, что лайков нет), тот же запрос делает сама
      // программа (ya_http) — ответ приходит строкой. Для «Мне нравится» в журнал — размер ответа и число треков.
      if (/^https:\/\/api\.music\.yandex\.net\//.test(u)) {
        var likes = /\/likes\/tracks$/.test(e.u);
        var count = function (t) { try { var d = JSON.parse(t); var l = d && d.result && d.result.library; return l ? (l.tracks || []).length + ' треков, ревизия ' + (l.revision != null ? l.revision : '?') : 'нет library: ' + Object.keys((d && d.result) || d || {}).slice(0, 6).join(','); } catch (x) { return '—'; } };
        var parses = function (t) { if (!t) return r.status === 204; try { JSON.parse(t); return true; } catch (x) { return false; } };
        var viaApp = function (why) {
          var e2 = { at: e.at, m: e.m, u: e.u, auth: e.auth, via: 'программа', why: why };
          return invoke('ya_http', { url: u, method: o.method || 'GET', headers: h, body: typeof o.body === 'string' ? o.body : null }).then(function (x) {
            e2.st = x.status; e2.len = (x.body || '').length; if (likes) e2.n = count(x.body); note(e2);
            return new Response(x.status === 204 ? null : x.body, { status: x.status });
          }, function (x2) { e2.err = String((x2 && x2.message) || x2).slice(0, 160); note(e2); throw new Error(why); });
        };
        return r.text().then(function (t) {
          e.len = t.length;
          if (!parses(t)) { e.err = 'ответ не JSON (' + t.length + ' байт)'; note(e); return viaApp(e.err); }
          if (likes) e.n = count(t);
          note(e);
          return new Response(r.status === 204 ? null : t, { status: r.status, statusText: r.statusText, headers: r.headers });
        }, function (x) { e.err = 'ответ не прочитался: ' + String((x && x.message) || x).slice(0, 120); note(e); return viaApp(e.err); });
      }
      note(e); return r;
    }, function (err) { e.ms = Date.now() - t0; e.err = String((err && err.message) || err).replace(/y0_[\w-]+|OAuth [\w-]+/g, '[токен]').slice(0, 200); if (h.Authorization) e.err += ' (токен: ' + tokShape(String(h.Authorization).slice(6)) + ')'; note(e); throw err; });
  }

  // yandex.js вызывает ys.add({ urls, key, codec }) → адрес pulseya:// (регистрирует программа)
  window.__PULSE_TAURI__ = {
    fetch: hfetch,
    yaAdd: function (o) { return invoke('ya_add', { urls: [].concat((o && o.urls) || []), key: (o && o.key) || null, codec: (o && o.codec) || null }); },
  };

  // Токен из поля ввода: на Mac в него попадало что-то длиннее 4096 символов, и заголовок Authorization с таким
  // значением WebKit отвергал сразу («Type error»). Достаём сам токен: из адреса после access_token=, либо токен
  // вида y0_… / AQAAAA… из любого текста, без пробелов и переносов. Сам токен никуда не пишется — в журнал
  // попадает только его «форма»: длина, есть ли не-латинские символы, пробелы, на что похоже.
  function tokShape(t) {
    t = String(t || '');
    return 'длина ' + t.length + (/[^\x20-\x7e]/.test(t) ? ', есть не-латинские/служебные символы' : '') + (/\s/.test(t) ? ', есть пробелы/переносы' : '') +
      (/access_token=/.test(t) ? ', адрес с access_token' : /^y0_/.test(t) ? ', вид y0_' : /^AQAA/.test(t) ? ', вид AQAA' : ', вид неизвестен');
  }
  var shapes = {};
  function tok(t) {
    var raw = String(t || ''), v = raw;
    var m = raw.match(/access_token=([^&\s#"'<>]+)/);
    if (m) v = m[1];
    else { var k = raw.match(/(?:^|[^A-Za-z0-9_-])((?:y0_|AQAAAA)[A-Za-z0-9_-]{20,})/); if (k) v = k[1]; else v = raw.replace(/\s+/g, ''); }
    try { v = decodeURIComponent(v); } catch (x) {}
    if (raw && !shapes[raw.length]) { shapes[raw.length] = 1; if (v !== raw) enote('token', 'введено: ' + tokShape(raw) + ' → взят токен: ' + tokShape(v)); }
    return v;
  }
  // похоже ли на токен: только латиница, цифры, «._-», разумная длина. Иначе это не токен — в запрос его не кладём
  // (WebKit отвергает такой заголовок, и выглядело бы как «Яндекс не отвечает»).
  function tokOk(v) { return !v || (v.length <= 300 && /^[A-Za-z0-9._-]+$/.test(v)); }
  function notToken(raw) {
    return 'В поле вставлен не токен (' + String(raw || '').length + ' символов, в тексте нет access_token и нет токена вида y0_…). ' +
      'Нажмите «Получить токен» — откроется окно входа в Яндекс, и программа сама заберёт токен';
  }

  // «Без потерь»: запасной путь Яндекса (MP3, подпись «Высокое») годится, только если без потерь честно не вышло.
  // yandex.js при любой ошибке запроса get-file-info молча берёт запасной путь — один сбой сети на смене трека
  // превращал FLAC в MP3 до конца трека. Здесь (yandex.js не меняется): причину сбоя запоминаем из его же журнала,
  // даём два повтора, перед ними — заново спрашиваем у Яндекса про Плюс (если он когда-то ответил «нет» по ошибке).
  var gfiWhy = {}, plusAt = 0;
  var cl0 = console.log.bind(console);
  console.log = function (a, id, arrow, msg) { try { if (a === '[ym] get-file-info') gfiWhy[String(id)] = String(msg || 'без причины'); } catch (x) {} return cl0.apply(console, arguments); };
  function streamQ(args) {
    var token = args[0], id = String(args[1] || '').split(':')[0], want = !args[2] || args[2] === 'lossless';
    var one = function () { delete gfiWhy[id]; return ya.stream.apply(ya, args); };
    var fell = function (v) { return !!(want && token && v && !v.lossless && !v.preview && v.quality === 'hq'); };
    return one().then(function (v) {
      if (!fell(v)) return v;
      var n = 0;
      var again = function (v0) {
        if (n >= 2) return v0;
        var d = [400, 1500][n++];
        var prep = (gfiWhy[id] || Date.now() - plusAt < 300000) ? Promise.resolve() : (plusAt = Date.now(), Promise.resolve().then(function () { return ya.account(token); }).catch(function () {}));
        return prep.then(function () { return new Promise(function (r) { setTimeout(r, d); }); }).then(one).then(function (v1) { return fell(v1) ? again(v1) : v1; });
      };
      return again(v).then(function (r) {
        if (fell(r)) {
          r.why = gfiWhy[id] || 'Яндекс не подтвердил Плюс для аккаунта';
          enote('quality', 'трек ' + id + ': без потерь не вышло, играет запасной вариант (' + (r.codec || '?') + ' ' + (r.bitrate || '?') + ' кбит/с). Причина: ' + r.why);
        }
        return r;
      });
    });
  }

  var P = {};
  // как ym:<метод> в main.js: { ok, v, tokenProblem } или { ok: false, error }
  ['account', 'search', 'chart', 'artist', 'artistInfo', 'album', 'wave', 'waveFeedback', 'stream', 'lyrics', 'landing', 'playlist', 'likes', 'tracksById', 'likeSet'].forEach(function (m) {
    P[m] = function () {
      var args = Array.prototype.slice.call(arguments);
      if (args.length) {
        var raw0 = args[0]; args[0] = tok(args[0]);
        if (!tokOk(args[0])) {
          if (m === 'account') return Promise.resolve({ ok: true, v: { auth: false, kind: 'bad', error: notToken(raw0) }, tokenProblem: 'Токен не подошёл' });
          args[0] = '';
        }
      }
      return Promise.resolve().then(function () { return m === 'stream' ? streamQ(args) : ya[m].apply(ya, args); })
        .then(function (v) { return { ok: true, v: v, tokenProblem: ya.tokenProblem() }; })
        .catch(function (e) { console.log('[ym]', m, '→', e && e.message); return { ok: false, error: String((e && e.message) || e) }; });
    };
  });

  var win = function () { return T.window && T.window.getCurrentWindow ? T.window.getCurrentWindow() : null; };
  P.platform = ANDROID ? 'android' : MAC ? 'darwin' : WIN ? 'win32' : 'linux';

  // 0.63 мини-плеер: окно mini.html (Rust mini_open) — пульт. Сюда шлём ему состояние (pulse-mini), от него получаем
  // команды (pulse-mini-cmd): hello — прислать состояние заново, prev / toggle / next / open — для плеера (App.jsx)
  (function () {
    var TE = T.event, cbs = [], last = null;
    P.miniOpen = function () { return invoke('mini_open').then(function () { return { ok: true }; }).catch(function (e) { return { ok: false, error: String((e && e.message) || e).slice(0, 200) }; }); };
    P.miniState = function (s) { last = s; if (TE && TE.emitTo) TE.emitTo('mini', 'pulse-mini', s).catch(function () {}); };
    P.showMain = function () { try { var w = T.window.getCurrentWindow(); w.unminimize().catch(function () {}); w.show().catch(function () {}); w.setFocus().catch(function () {}); } catch (e) {} };
    P.onMiniCmd = function (cb) { cbs.push(cb); return function () { cbs = cbs.filter(function (x) { return x !== cb; }); }; };
    if (TE && TE.listen) TE.listen('pulse-mini-cmd', function (e) {
      var c = e && e.payload && e.payload.cmd;
      if (c === 'hello') { if (last) P.miniState(last); return; }
      cbs.forEach(function (f) { try { f(c); } catch (x) {} });
    }).catch(function () {});
  })();

  // 0.63 масштаб под окно: интерфейс сохраняет пропорции на любом экране — от маленького окна до телевизора. Весь
  // интерфейс увеличивается или уменьшается целиком (масштаб страницы, как Ctrl +/−), чтобы окно вмещало то же, что
  // окно 1280×800 при обычном масштабе: z = min(ширина / 1280, высота / 800) в логических точках. Лишняя ширина или
  // высота (широкий монитор, вертикальный экран) достаётся раскладке, как раньше. --pz на <html> — для того, что должно
  // остаться размером с системные кнопки окна (светофор Mac, кнопки Windows, полоса перетаскивания).
  // Выключается в настройках («Масштаб под размер окна») — тогда обычный масштаб 1.
  (function () {
    var TW = window.__TAURI__ && window.__TAURI__.window, TV = window.__TAURI__ && window.__TAURI__.webview;
    var REF_W = 1280, REF_H = 800, cur = 1, on = true, tm = 0;
    // Android: раскладка для телефона, страница в обычном масштабе (размеры — в точках экрана)
    if (ANDROID) { P.fitZoom = function () { return 1; };   /* setFit/getFit нет: в настройках нет и пункта «Масштаб под размер окна» */ try { document.documentElement.style.setProperty('--pz', '1'); } catch (e) {} return; }
    try { on = localStorage.getItem('pulse.fit') !== '0'; } catch (e) {}
    P.fitZoom = function (lw, lh, enabled) { if (!enabled || !(lw > 0) || !(lh > 0)) return 1; var z = Math.min(lw / REF_W, lh / REF_H); return Math.max(0.2, Math.min(6, Math.round(z * 1000) / 1000)); };
    var setPz = function (z) { try { document.documentElement.style.setProperty('--pz', String(z)); } catch (e) {} };
    setPz(1);
    if (!TW || !TV || !TV.getCurrentWebview) { P.setFit = function () {}; P.getFit = function () { return false; }; return; }
    var w = TW.getCurrentWindow(), wv = TV.getCurrentWebview();
    // 24.12 свёрнутое окно Windows называет крошечный размер (вплоть до 0×0): масштаб ужимался до 0,2, и при разворачивании
    // на миг появлялся уменьшенный Пульс. Меньше наименьшего размера окна не бывает — такой размер пропускаем.
    // С этой сборки масштаб ставит сама программа, вместе с размером окна (fit_set в lib.rs): кадра со старым масштабом нет
    var native = false;
    window.__pulseFit = function (z) { if (z > 0) { cur = z; setPz(z); } };   // зовёт программа, когда сменила масштаб
    var apply = function () {
      Promise.all([w.innerSize(), w.scaleFactor()]).then(function (r) {
        if (native || r[0].width / r[1] < 400 || r[0].height / r[1] < 240) return;
        var z = P.fitZoom(r[0].width / r[1], r[0].height / r[1], on);
        if (Math.abs(z - cur) < 0.004) return;
        cur = z; setPz(z);
        return wv.setZoom(z);
      }).catch(function () {});   // нет разрешения или окна — остаётся обычный масштаб
    };
    try { w.onResized(function () { clearTimeout(tm); tm = setTimeout(apply, 30); }); } catch (e) {}
    var tell = function () { return window.__TAURI__.core.invoke('fit_set', { on: on }).then(function (z) { native = true; if (P.local) P.local.canCover = true; clearTimeout(tm); window.__pulseFit(z); }).catch(function () { native = false; }); };
    try { w.onScaleChanged(function () { apply(); }); } catch (e) {}
    P.setFit = function (v) { on = !!v; try { localStorage.setItem('pulse.fit', on ? '1' : '0'); } catch (e) {} cur = -1; if (native) tell(); else apply(); };
    P.getFit = function () { return on; };
    tell().then(apply);
  })();
  // как app:version в Electron — функция, возвращающая обещание (Program.jsx вызывает window.pulse.version())
  P.version = function () { return invoke('app_version').catch(function () { return { version: '0.38.0 (Tauri)' }; }); };
  P.initialToken = token0;
  // аккаунт Пульса (друзья, чаты, Искра): ключи — в Связке ключей программы (как social.bin в Electron)
  P.socialGet = function () { return invoke('social_get'); };
  P.socialSet = function (p) { return invoke('social_set', { patch: p || {} }); };
  // 0.44.1 прежние ключи этого компьютера — открыть старые сообщения (на Mac может спросить пароль Связки ключей)
  P.socialOld = function () { return invoke('social_old'); };
  // 23.12 Windows: WebView2 не открывает адреса вида pulsefile://… — свои схемы программы там доступны только как
  // http://pulsefile.localhost/… (на Mac — наоборот). Интерфейс и сохранённые списки везде хранят pulsefile://, поэтому адрес
  // меняется в последний момент: у картинок, в плашке Windows «сейчас играет» и по запросу (P.fileUrl)
  var fileUrl = function (u) { return (WIN || ANDROID) && typeof u === 'string' && u.indexOf('pulsefile://') === 0 ? 'http://pulsefile.localhost/' + u.slice(12) : u; };
  P.fileUrl = fileUrl;
  if ((WIN || ANDROID) && typeof HTMLImageElement !== 'undefined') {
    try {
      var IP = HTMLImageElement.prototype, sd = Object.getOwnPropertyDescriptor(IP, 'src'), sa = Element.prototype.setAttribute;
      Object.defineProperty(IP, 'src', { configurable: true, enumerable: sd.enumerable, get: function () { return sd.get.call(this); }, set: function (v) { sd.set.call(this, fileUrl(v)); } });
      IP.setAttribute = function (n, v) { return sa.call(this, n, n === 'src' ? fileUrl(v) : v); };
      if (typeof window.MediaMetadata === 'function') {
        var MM = window.MediaMetadata;
        var MM2 = function MediaMetadata(o) { o = Object.assign({}, o); if (o.artwork) o.artwork = [].concat(o.artwork).map(function (a) { return Object.assign({}, a, { src: fileUrl(a.src) }); }); return new MM(o); };
        MM2.prototype = MM.prototype; window.MediaMetadata = MM2;
      }
    } catch (e) { enote('local', 'адреса обложек: ' + e); }
  }
  // своя музыка (library.rs): окно получает список и адреса pulsefile://, не сами пути к файлам
  var dropAt = 0, dropPaths = [];
  try {
    T.event.listen('tauri://drag-drop', function (e) {
      var ps = (e && e.payload && e.payload.paths) || []; if (!ps.length) return;
      dropAt = Date.now(); dropPaths = ps;
      // открыта «Запись CD» — файлы идут в список диска, а не в «Мою музыку»: окну передаём обычное событие drop
      // (страница сама вызовет cd.addFiles, пути возьмутся отсюда)
      // 23.12 окно записи теперь внутри Пульс Studio (.rc) — считается открытым, только если его видно на экране
      // 24.12 открыто «Оформить альбом» — картинка становится обложкой, а не ищется как музыка
      if (document.querySelector('.dc-b') && ps.some(function (p) { return /\.(jpe?g|png|webp|gif|bmp|avif)$/i.test(p); })) { var pic = ps.filter(function (p) { return /\.(jpe?g|png|webp|gif|bmp|avif)$/i.test(p); })[0]; invoke('local_pic_read', { path: pic }).then(function (b) { document.dispatchEvent(new CustomEvent('pulse-pic', { detail: b })); }, function (x) { document.dispatchEvent(new CustomEvent('pulse-pic', { detail: '', bubbles: false })); enote('local', 'картинка: ' + x); }); return; }
      var cdp = document.querySelector('.cd-page') || document.querySelector('.rc');
      if (cdp) { var cr = cdp.getBoundingClientRect(); if (cr.bottom < innerHeight * 0.25 || cr.top > innerHeight * 0.75) cdp = null; }
      if (cdp) {
        try { var dt = new DataTransfer(); ps.forEach(function (p) { dt.items.add(new File([], String(p).split(/[\\/]/).pop() || 'file')); }); cdp.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: dt })); }
        catch (x) { enote('cd', 'перетаскивание: ' + x); }
        return;
      }
      // перетащили музыку или папки на окно — добавляем в «Мою музыку» (как перетаскивание в Electron-версии)
      invoke('local_add', { paths: ps.slice(0, 200) }).then(function (n) { if (n) enote('local', 'перетащено: добавлено ' + n); }).catch(function (x) { enote('local', 'перетаскивание: ' + x); });
    });
  } catch (x) {}
  var localSubs = { changed: [], progress: [] };
  try { T.event.listen('pulse-local', function (e) { var p = e && e.payload; if (!p) return; (localSubs[p.k] || []).forEach(function (f) { try { f(p.v); } catch (x) {} }); }); } catch (x) {}
  var sub = function (k) { return function (cb) { localSubs[k].push(cb); return function () { localSubs[k] = localSubs[k].filter(function (f) { return f !== cb; }); }; }; };
  var phoneMusic = function (folder) {
    return invoke('plugin:pulse-mobile|music', { folder: !!folder }).then(function (r) {
      if (!r || r.denied) return -1; if (r.foreign) return -2; var ps = r.paths || []; if (!ps.length) return folder ? 0 : -3;
      return invoke('local_add', { paths: ps }).then(function (n) { if (!n) { invoke('local_rescan'); return folder ? 0 : -4; } return n; });
    });
  };
  P.local = {
    canCover: ANDROID,
    list: function () { return invoke('local_list'); },
    // Android: pick — папка, pickFiles — вся музыка телефона. Ответ: сколько папок добавлено; −1 — нет разрешения, −2 — папка не с телефона
    pick: function () { return ANDROID ? phoneMusic(true) : invoke('local_pick'); },
    pickFiles: function () { return ANDROID ? phoneMusic(false) : invoke('local_pick_files'); },
    // перетаскивание: пути приходят от программы (событие tauri://drag-drop) — уже добавлены
    drop: function () { return Promise.resolve(Date.now() - dropAt < 3000 ? dropPaths.length : 0); },
    remove: function (root) { return invoke('local_remove', { root: String(root || '') }); },
    rescan: function () { return invoke('local_rescan'); },
    hide: function (ids) { return invoke('local_hide', { ids: [].concat(ids || []).map(String) }); },
    unhide: function () { return invoke('local_unhide'); },
    reveal: function (id) { return invoke('local_reveal', { id: String(id || '') }); },
    coverSet: function (id, side, data, folder) { return invoke('local_cover_set', { id: String(id || ''), side: side === 'b' ? 'b' : 'f', data: String(data || ''), folder: !!folder }); },
    coverReset: function (id, side) { return invoke('local_cover_reset', { id: String(id || ''), side: side === 'b' ? 'b' : 'f' }); },
    onChange: sub('changed'),
    onProgress: sub('progress'),
  };
  P.saveToken = function (t) { var v = tok(t); if (!tokOk(v)) { enote('token', 'не сохранён: ' + tokShape(v)); return Promise.resolve(false); } return invoke('token_set', { token: v }).then(function (where) { enote('token', 'сохранён: ' + where); return true; }, function (e) { enote('token', 'не сохранён: ' + e); return false; }); };
  P.openExternal = function (u) {
    u = String(u || '');
    // «Получить токен» → окно входа в Яндекс внутри программы (токен программа заберёт сама)
    if (/^https:\/\/oauth\.yandex\.(ru|com)\/authorize/i.test(u)) return invoke('ya_login').then(function () { return true; }, function (e) { enote('login', String(e)); return false; });
    if (!/^https:\/\//i.test(u)) return Promise.resolve(false);
    return (T.opener && T.opener.openUrl ? T.opener.openUrl(u) : Promise.reject(new Error('нет opener'))).then(function () { return true; }, function (e) { console.log('[pulse] openExternal', e); return false; });
  };
  // «Войти через браузер»: та же страница входа в обычном браузере — запасной путь, адрес человек вставит сам
  P.openLoginPage = function (u) { u = String(u || ''); if (!/^https:\/\/oauth\.yandex\.(ru|com)\/authorize/i.test(u) || !(T.opener && T.opener.openUrl)) return Promise.resolve(false); return T.opener.openUrl(u).then(function () { return true; }, function (e) { enote('login', 'браузер: ' + e); return false; }); };
  P.yaFmt = function (u) { return invoke('ya_fmt', { url: String(u || '') }); };
  // как win:fs: без аргумента — переключить; возвращает, во весь ли экран теперь
  P.fullscreen = function (v) {
    var w = win(); if (!w) return Promise.resolve(false);
    return w.isFullscreen().then(function (cur) { var next = v == null ? !cur : !!v; return (next === cur ? Promise.resolve() : w.setFullscreen(next)).then(function () { return next; }); }).catch(function () { return false; });
  };
  // Android: окно всегда во весь экран под системными полосами — кнопки «во весь экран» нет
  if (ANDROID) { delete P.fullscreen; }
  P.onFullscreen = function (cb) {
    var w = win(); if (!w) return function () {};
    var off = null, dead = false, last = null;
    w.onResized(function () { w.isFullscreen().then(function (v) { if (v !== last) { last = v; cb(!!v); } }); }).then(function (u) { if (dead) u(); else off = u; });
    return function () { dead = true; if (off) off(); };
  };
  // обновления по воздуху (updater.rs): те же ответы, что у upd:* в Electron-версии
  var updErr = function (e) { return { ok: false, error: String((e && e.message) || e) }; };
  P.update = {
    check: function () { return invoke('upd_check').catch(updErr); },
    install: function () { return invoke('upd_install').catch(updErr); },
    prepare: function () { return invoke('upd_prepare').catch(updErr); },
    restart: function () { return invoke('upd_restart').catch(function () {}); },
    ok: function () { return invoke('ota_ok').catch(function () { return null; }); },   // интерфейс открылся (ota.rs)
    ready: function () { return invoke('upd_ready').catch(function () { return null; }); },
    onProgress: function (cb) {
      var off = null, dead = false;
      try { T.event.listen('pulse-upd', function (e) { try { cb(e && e.payload); } catch (x) {} }).then(function (u) { if (dead) u(); else off = u; }); } catch (x) {}
      return function () { dead = true; if (off) off(); };
    },
  };

  // ——— этап 6.3: то, что в Electron делал главный процесс (cd.rs, extras.rs); ответы — как у Electron-версии
  var listen = function (ev, cb) {
    var off = null, dead = false;
    try { T.event.listen(ev, function (e) { try { cb(e && e.payload); } catch (x) {} }).then(function (u) { if (dead) u(); else off = u; }); } catch (x) {}
    return function () { dead = true; if (off) off(); };
  };
  P.discord = {
    enable: function (v) { return invoke('discord_enable', { v: !!v }).catch(function () { return 'off'; }); },
    set: function (t) { return invoke('discord_set', { t: t && typeof t === 'object' ? t : null }).catch(function () { return 'off'; }); },
    state: function () { return invoke('discord_state').catch(function () { return 'off'; }); },
    onState: function (f) { return listen('pulse-discord', f); },
  };
  P.openDevTools = function () { return invoke('dev_devtools').catch(function () { return { ok: false }; }); };
  P.devUnlock = function (pw) { return invoke('dev_unlock', { pw: String(pw || '') }); };
  P.online = function () { return invoke('online_get').catch(function () { return { ok: false, error: 'Нет ответа' }; }); };
  P.perf = function () { return invoke('perf_info'); };
  P.perfSlow = function (v) { return invoke('perf_slow', { v: !!v }).catch(function () { return false; }); };
  P.perfUnsafe = function () { return invoke('perf_unsafe').catch(function () { return false; }); };
  P.relaunch = function () { return invoke('perf_relaunch').catch(function () {}); };
  P.audioCors = function (u) { return invoke('audio_cors', { url: String(u || '') }).catch(function () { return false; }); };
  // 0.61 вход через Яндекс не сохранился — сказать человеку (окно Пульса при этом остаётся открытым)
  try { listen('pulse-login', function (v) { if (v && v.closed) { try { window.dispatchEvent(new CustomEvent('pulse:login-closed')); } catch (e) {} return; } if (v && v.ok === false) { try { window.dispatchEvent(new CustomEvent('pulse:msg', { detail: String(v.error || 'Вход не завершился — попробуйте ещё раз') })); } catch (e) {} } }); } catch (e) {}
  P.onPower = function (cb) { return listen('pulse-power', function (v) { cb(!!v); }); };
  // запись CD и «WAV для CD»: звук кусками — сырыми байтами (без перевода в JSON)
  var ab = function (d) { return d instanceof ArrayBuffer ? new Uint8Array(d) : ArrayBuffer.isView(d) ? new Uint8Array(d.buffer, d.byteOffset, d.byteLength) : new Uint8Array(0); };
  P.cd = {
    drives: function () { return invoke('cd_drives'); },
    begin: function (n) { return invoke('cd_begin', { n: n | 0 }); },
    put: function (id, i, data, mode) { return invoke('cd_put', ab(data), { headers: { 'x-id': String(id), 'x-i': String(i | 0), 'x-mode': String(mode | 0) } }).catch(function (e) { return { ok: false, err: String(e) }; }); },
    burn: function (id, o) { return invoke('cd_burn', { id: String(id), o: o || {} }); },
    eject: function (d) { return invoke('cd_eject', { d: String(d == null ? '' : d) }); },
    cancel: function () { return invoke('cd_cancel'); },
    onProgress: function (cb) { return listen('pulse-cd', cb); },
    pickFiles: function () { return invoke('cdw_pick_files'); },
    pickFolder: function () { return invoke('cdw_pick_folder'); },
    // перетащенные в окно файлы: пути пришли от программы (tauri://drag-drop), окну они не видны
    addFiles: function () { var ps = Date.now() - dropAt < 3000 ? dropPaths.slice(0, 2000) : []; dropAt = 0; return invoke('cdw_add_paths', { paths: ps }); },
    pickOut: function (cur) { return invoke('cdw_pick_out', { cur: typeof cur === 'string' ? cur : null }); },
    piece: function (file, s, e) {
      return invoke('cd_piece', { file: String(file), s: +s || 0, e: +e || 0 }).then(function (buf) {
        var u = new Uint8Array(buf); var seg = u[0] === 1;
        return { ok: true, seg: seg, at: seg ? Math.max(0, +s || 0) : 0, data: u.slice(1).buffer };
      }, function (er) { return { ok: false, err: String((er && er.message) || er) }; });
    },
    wavOpen: function (dir, name, mode) { return invoke('cdw_open', { dir: String(dir || ''), name: String(name || ''), mode: mode || null }); },
    wavWrite: function (id, data) { return invoke('cdw_write', ab(data), { headers: { 'x-id': String(id) } }).catch(function (e) { return { ok: false, err: String(e) }; }); },
    wavFinish: function (id, n) { return invoke('cdw_finish', { id: String(id), n: Math.max(0, n | 0) }); },
    wavAbort: function (id) { return invoke('cdw_abort', { id: String(id) }); },
    reveal: function (p) { return invoke('cdw_reveal', { p: String(p || '') }); },
  };
  if (ANDROID) delete P.cd;   // привода у телефона нет

  // ——— шапка окна. В Electron полоса .win-drag таскала окно (-webkit-app-region), а на Windows системные кнопки
  // «свернуть / развернуть / закрыть» рисовались поверх тёмного фона (titleBarOverlay, высота 40, значки #c7c7cc).
  // В Tauri: полосе даём data-tauri-drag-region (таскание и двойной щелчок — развернуть), а на Windows рисуем те же
  // кнопки сами — в стиле Windows 11, на том же месте и того же размера. Исходники интерфейса не меняются.
  (function () {
    var queued = false;
    var mark = function () { queued = false; try { var l = document.querySelectorAll('.win-drag:not([data-tauri-drag-region])'); for (var i = 0; i < l.length; i++) l[i].setAttribute('data-tauri-drag-region', ''); } catch (x) {} };
    var start = function () {
      if (typeof document.querySelectorAll !== 'function' || !document.documentElement) return;
      mark();
      try { new MutationObserver(function () { if (!queued) { queued = true; requestAnimationFrame(mark); } }).observe(document.documentElement, { childList: true, subtree: true }); } catch (x) {}
      if (!WIN) return;
      var w = win(); if (!w || !document.head || !document.body) return;
      // 0.62 значки — SVG, а не шрифт Segoe: стили Пульса задают шрифт всем кнопкам (html.mk button), и значки из
      // Segoe Fluent Icons / MDL2 превращались в пустые квадраты или «плыли». Плюс полный сброс чужих правил (нажатие
      // не сжимает кнопку, нет скруглений и теней), цвета — по теме: тёмная — светлые значки, светлая — тёмные
      var css = document.createElement('style');
      var B0 = 'body .pulse-cap>button.pc', B = 'html ' + B0;
      css.textContent = 'html body .pulse-cap{position:fixed!important;top:0!important;right:0!important;height:calc(40px / var(--pz,1))!important;display:flex!important;z-index:2147483000!important;-webkit-app-region:no-drag;user-select:none;-webkit-user-select:none;pointer-events:auto}' +
        B + '{all:unset;box-sizing:border-box!important;position:relative!important;width:calc(46px / var(--pz,1))!important;height:calc(40px / var(--pz,1))!important;display:flex!important;align-items:center!important;justify-content:center!important;color:#e4e4e8!important;background:transparent!important;border-radius:0!important;box-shadow:none!important;transform:none!important;cursor:default!important;transition:background-color .1s linear,color .1s linear!important}' +
        B + '::before,' + B + '::after{content:none!important;display:none!important}' +   // стеклянный блик кнопок Пульса (::after) сюда не нужен
        B + ' svg{width:calc(10px / var(--pz,1));height:calc(10px / var(--pz,1));display:block;overflow:visible;shape-rendering:crispEdges;pointer-events:none}' +
        B + ' svg *{fill:none;stroke:currentColor;stroke-width:1;vector-effect:non-scaling-stroke}' +
        B + ':hover{background:rgba(255,255,255,.08)!important;color:#fff!important}' + B + ':active{background:rgba(255,255,255,.05)!important;transform:none!important}' +
        B + '.x:hover{background:#c42b1c!important;color:#fff!important}' + B + '.x:active{background:#b33228!important}' +
        B + ':focus-visible{outline:2px solid currentColor!important;outline-offset:-4px!important}' +
        'html.pulse-fs .pulse-cap{display:none!important}' +
        'html.pulse-blur ' + B0 + ':not(:hover){color:rgba(228,228,232,.5)!important}' +
        // светлая тема: тёмные значки; лёгкий светлый ореол, чтобы не терялись на фото исполнителя в шапке
        'html.mkl ' + B0 + '{color:#1b1b1f!important}html.mkl ' + B0 + ' svg{filter:drop-shadow(0 0 1.5px rgba(255,255,255,.85))}' +
        'html.mkl ' + B0 + ':hover{background:rgba(0,0,0,.06)!important;color:#000!important}html.mkl ' + B0 + ':active{background:rgba(0,0,0,.04)!important}' +
        'html.mkl ' + B0 + '.x:hover{background:#c42b1c!important;color:#fff!important}html.mkl ' + B0 + '.x:hover svg{filter:none}' +
        'html.mkl.pulse-blur ' + B0 + ':not(:hover){color:rgba(27,27,31,.45)!important}';
      // 23.12 Пульс Studio: комната, проигрыватели и запись — светлые, белые значки там пропадали (класс ставит StudioNav)
      css.textContent += css.textContent.slice(css.textContent.indexOf('html.mkl ')).replace(/html\.mkl/g, 'html.st-light');
      document.head.appendChild(css);
      var box = document.createElement('div'); box.className = 'pulse-cap'; box.setAttribute('role', 'group'); box.setAttribute('aria-label', 'Окно');
      var SVG = {
        min: '<svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5.5H10"/></svg>',
        max: '<svg viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" rx="1"/></svg>',
        res: '<svg viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="2.5" width="7" height="7" rx="1"/><path d="M2.5 2.5V1.5a1 1 0 0 1 1-1h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-1"/></svg>',
        x: '<svg viewBox="0 0 10 10" aria-hidden="true" style="shape-rendering:geometricPrecision"><path d="M0.5 0.5L9.5 9.5M9.5 0.5L0.5 9.5"/></svg>'
      };
      var mk = function (icon, title, cls, fn) { var b = document.createElement('button'); b.type = 'button'; b.className = 'pc' + (cls ? ' ' + cls : ''); b.innerHTML = SVG[icon]; b.setAttribute('aria-label', title); b.dataset.tip = title; b.addEventListener('click', function (e) { e.stopPropagation(); fn(); }); b.addEventListener('mousedown', function (e) { e.stopPropagation(); }); box.appendChild(b); return b; };
      mk('min', 'Свернуть', '', function () { w.minimize(); });
      var mx = mk('max', 'Развернуть', '', function () { w.toggleMaximize(); });
      mk('x', 'Закрыть', 'x', function () { w.close(); });
      document.body.appendChild(box);
      var sync = function () {
        w.isMaximized().then(function (m) { mx.innerHTML = SVG[m ? 'res' : 'max']; var t = m ? 'Свернуть в окно' : 'Развернуть'; mx.setAttribute('aria-label', t); mx.dataset.tip = t; }).catch(function () {});
        w.isFullscreen().then(function (f) { document.documentElement.classList.toggle('pulse-fs', !!f); }).catch(function () {});
      };
      sync(); try { w.onResized(sync); } catch (x) {}
      // окно не в фокусе — значки бледнее, как у системных кнопок Windows
      try { w.onFocusChanged(function (e) { document.documentElement.classList.toggle('pulse-blur', !(e && e.payload)); }); } catch (x) {}
    };
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start); else start();
  })();
  // 0.44.1 системное меню правой кнопки (в нём «Перезагрузить», «Проверить элемент») — только в полях ввода: там нужны
  // «Вырезать / Копировать / Вставить». Свои меню Пульса (треки, альбомы) работают как раньше
  if (document.addEventListener) document.addEventListener('contextmenu', function (e) {
    var t = e.target, ed = t && t.closest && t.closest('input, textarea, [contenteditable=""], [contenteditable="true"]');
    if (!ed) e.preventDefault();
  });
  P.onAiStatus = function () { return function () {}; };
  P.aiStatus = function () { return Promise.resolve(null); };

  // 0.61 рекомендации: похожие треки (/tracks/{id}/similar — тот же метод, что tracks_similar в MarshalX/yandex-music-api).
  // yandex.js не меняется, поэтому запрос и перевод трека в простой вид — здесь, как в yandex.js (track()).
  function ymTrack(t) {
    if (!t || t.available === false || !t.title) return null;
    var al = (t.albums || [])[0]; var cov = function (u, s) { return u ? 'https://' + String(u).replace('%%', s || '400x400') : ''; };
    return { id: String(t.id), title: t.title + (t.version ? ' (' + t.version + ')' : ''), artist: (t.artists || []).map(function (a) { return a.name; }).filter(Boolean).join(', '),
      artists: (t.artists || []).map(function (a) { return { id: String(a.id), name: a.name }; }), album: al ? { id: String(al.id), title: al.title, year: al.year } : null,
      cover: cov(t.coverUri || (al && al.coverUri)), coverBig: cov(t.coverUri || (al && al.coverUri), '1000x1000'), dur: Math.round((t.durationMs || 0) / 1000),
      explicit: t.contentWarning === 'explicit', genre: (al && al.genre) || '',
      lyrics: t.lyricsInfo ? (t.lyricsInfo.hasAvailableSyncLyrics ? 2 : t.lyricsInfo.hasAvailableTextLyrics ? 1 : 0) : null };
  }
  P.similarTracks = function (token, id) {
    var t = tok(token); if (!tokOk(t)) t = '';
    if (!/^\d+$/.test(String(id || ''))) return Promise.resolve({ ok: false, error: 'не трек Яндекса' });
    var h = { 'X-Yandex-Music-Client': 'YandexMusicAndroid/24023621', 'Accept-Language': 'ru', 'User-Agent': 'Yandex-Music-API' };
    if (t) h.Authorization = 'OAuth ' + t;
    return hfetch('https://api.music.yandex.net/tracks/' + id + '/similar', { method: 'GET', headers: h }).then(function (r) {
      return r.text().then(function (x) {
        if (!r.ok) return { ok: false, error: 'Яндекс ответил ' + r.status };
        var d = null; try { d = JSON.parse(x); } catch (e) { return { ok: false, error: 'не JSON' }; }
        var res = (d && d.result) || {};
        return { ok: true, v: (res.similarTracks || []).map(ymTrack).filter(Boolean) };
      });
    }, function (e) { return { ok: false, error: String((e && e.message) || e).slice(0, 200) }; });
  };

  // 0.62 станция настроения Яндекса (подборка, размеченная по настроению) — для фильтров «Моего пульса».
  // Какие станции есть, узнаём у самого Яндекса (/rotor/stations/list) — по типу «mood» и тегу, иначе по названию;
  // нет подходящей — пусто, и Пульс берёт настроение из волны и своей проверки жанров.
  var moodTags = { calm: [/^calm/, /relax/, /^dream/, /спокой/i], sad: [/^sad/, /lonel/, /грус/i], active: [/^energ/, /^active/, /^power/, /бодр|энерг/i], fun: [/^happy/, /^fun/, /^party/, /весел|весёл/i] };
  var stList = null, stAt = 0;
  function yaJson(path, t) {
    var h = { 'X-Yandex-Music-Client': 'YandexMusicAndroid/24023621', 'Accept-Language': 'ru', 'User-Agent': 'Yandex-Music-API' };
    if (t) h.Authorization = 'OAuth ' + t;
    return hfetch('https://api.music.yandex.net' + path, { method: 'GET', headers: h }).then(function (r) {
      return r.text().then(function (x) { if (!r.ok) throw new Error('Яндекс ответил ' + r.status); return (JSON.parse(x) || {}).result; });
    });
  }
  P.moodStation = function (token, mood) {
    var t = tok(token); if (!tokOk(t)) t = '';
    var rx = moodTags[mood]; if (!rx) return Promise.resolve({ ok: true, v: [] });
    var list = stList && Date.now() - stAt < 864e5 ? Promise.resolve(stList) : yaJson('/rotor/stations/list?language=ru', t).then(function (l) { stList = l || []; stAt = Date.now(); return stList; });
    return list.then(function (l) {
      var st = (l || []).map(function (x) { return x && x.station; }).filter(function (x) { return x && x.id; });
      var hit = null;
      for (var i = 0; i < rx.length && !hit; i++) hit = st.find(function (x) { return x.id.type === 'mood' && (rx[i].test(String(x.id.tag)) || rx[i].test(String(x.name || ''))); }) || null;
      if (!hit) return { ok: true, v: [] };
      return yaJson('/rotor/station/' + encodeURIComponent(hit.id.type + ':' + hit.id.tag) + '/tracks?settings2=true', t).then(function (r) {
        return { ok: true, v: ((r && r.sequence) || []).map(function (x) { return ymTrack(x && x.track); }).filter(Boolean), station: hit.id.type + ':' + hit.id.tag };
      });
    }).catch(function (e) { return { ok: false, error: String((e && e.message) || e).slice(0, 200) }; });
  };

  // 0.61 DNA: открытые музыкальные справочники (MusicBrainz, Wikidata, Википедия, Cover Art Archive). Только GET, только эти
  // адреса (то же записано в capabilities/main.json), с понятным User-Agent — его требуют правила MusicBrainz и Wikimedia.
  // Ответ — { ok, status, text } или { ok: false, error }: разбор и ограничение частоты — в services/dna/net.js.
  var WEB_OK = /^https:\/\/(musicbrainz\.org|coverartarchive\.org|ru\.wikipedia\.org|en\.wikipedia\.org|www\.wikidata\.org|commons\.wikimedia\.org)\//;
  var webUa = '';
  P.web = function (u) {
    u = String(u || '');
    if (!WEB_OK.test(u)) return Promise.resolve({ ok: false, error: 'адрес не из списка DNA' });
    var ua = webUa ? Promise.resolve(webUa) : P.version().then(function (v) { webUa = 'Pulse/' + String((v && v.version) || '0').replace(/[^\w.]/g, '') + ' ( pulsmusic.ru@gmail.com )'; return webUa; });
    return ua.then(function (agent) {
      return T.http.fetch(u, { method: 'GET', headers: { 'User-Agent': agent, 'Api-User-Agent': agent, Accept: 'application/json', Origin: '' }, connectTimeout: 15000 });
    }).then(function (r) { return r.text().then(function (t) { return { ok: r.status >= 200 && r.status < 300, status: r.status, text: t, retry: r.headers && r.headers.get ? r.headers.get('retry-after') : null }; }); },
      function (e) { return { ok: false, status: 0, error: String((e && e.message) || e).slice(0, 200) }; });
  };

  // 0.63 «Поделиться картинкой»: обложка из Яндекса — данными (иначе холст «испачкан» чужой картинкой и не сохраняется),
  // готовая картинка — в файл через окно «Сохранить»
  P.coverData = function (u) {
    u = String(u || '');
    if (!/^https:\/\/[a-z0-9.-]+\.yandex\.net\//.test(u)) return Promise.resolve('');
    return T.http.fetch(u, { method: 'GET', connectTimeout: 15000 }).then(function (r) {
      if (!r.ok) return '';
      var ct = (r.headers && r.headers.get && r.headers.get('content-type')) || 'image/jpeg';
      return r.arrayBuffer().then(function (ab) { var b = new Uint8Array(ab), s = ''; for (var i = 0; i < b.length; i += 32768) s += String.fromCharCode.apply(null, b.subarray(i, i + 32768)); return 'data:' + ct + ';base64,' + btoa(s); });
    }).catch(function () { return ''; });
  };
  // Android: галерея или системное «Поделиться» (плагин, команда pic); share — открыть «Поделиться»
  P.sharePic = ANDROID ? function (name, b64, share) { return invoke('plugin:pulse-mobile|pic', { name: String(name || ''), data: String(b64 || ''), share: !!share }); } : null;
  P.saveImage = function (name, bytes) { return invoke('save_image', { name: String(name || ''), data: Array.from(bytes || []) }).then(function (ok) { return { ok: !!ok }; }).catch(function (e) { return { ok: false, error: String((e && e.message) || e).slice(0, 200) }; }); };

  // 13.12 частота экрана (Android): что попросили у системы и что она разрешила — для «журнала звука»
  P.screenHz = function () { return ANDROID ? invoke('plugin:pulse-mobile|state').then(function (s) { return (s && s.hz) || ''; }, function () { return ''; }) : Promise.resolve(''); };

  // 12.12 прошлый вылет: паника Rust (last_crash), вылет Kotlin и причина закрытия от Android 11+ (плагин, команда crash).
  // Интерфейс кладёт это в «журнал звука». Каждая запись отдаётся один раз
  // 21.12 «играет на другом устройстве»: имя этого устройства от системы и платформа
  P.devPlat = ANDROID ? 'android' : MAC ? 'mac' : /Windows/.test(navigator.userAgent || '') ? 'win' : 'linux';
  P.deviceName = function () {
    return (ANDROID ? invoke('plugin:pulse-mobile|state').then(function (s) { return (s && s.devName) || ''; }) : invoke('device_name')).then(function (n) { return String(n || ''); }, function () { return ''; });
  };
  // 01.01 где играет (Android): выходы звука, подписка на изменения, настройки Bluetooth. Прежний APK этих команд не знает — тогда null
  if (ANDROID) {
    var outSubs = [], outNow = null;
    var outSay = function (v) { if (!v || !v.list) return; outNow = v; outSubs.forEach(function (f) { try { f(v); } catch (x) {} }); };
    window.__pulseOuts = outSay;
    P.outs = function () { return invoke('plugin:pulse-mobile|outs').then(function (r) { var v = null; try { v = JSON.parse(r.s); } catch (x) {} outSay(v); return v; }, function () { return null; }); };
    P.onOuts = function (f) { outSubs.push(f); if (outNow) f(outNow); return function () { outSubs = outSubs.filter(function (x) { return x !== f; }); }; };
    P.btSettings = function () { return invoke('plugin:pulse-mobile|btset'); };
    // 01.01.2027 можно ли сейчас подать звук: { ok } — ничего не играет, не звонок, телефон не в беззвучном. Прежний APK не знает — null, и звука нет
    P.quiet = function () { return invoke('plugin:pulse-mobile|quiet').then(function (r) { return r || null; }, function () { return null; }); };
  }
  // 23.12 значок программы: какой выбран ('' — эта сборка менять не умеет) и выбор. Android — плагин, компьютеры — Rust
  P.appIcon = function () {
    return (ANDROID ? invoke('plugin:pulse-mobile|appicon', { id: '' }).then(function (r) { return r && r.ok ? r.id : ''; }) : invoke('appicon_get')).then(function (x) { return String(x || ''); }, function () { return ''; });
  };
  P.setAppIcon = function (id) {
    return (ANDROID ? invoke('plugin:pulse-mobile|appicon', { id: String(id) }) : invoke('appicon_set', { id: String(id) })).then(function (r) { return r || { ok: false }; }, function (e) { return { ok: false, error: String((e && e.message) || e).slice(0, 200) }; });
  };
  // 23.12 «живая» тестовая сборка для компьютера (live.rs)
  if (!ANDROID) P.live = { go: function () { return invoke('live_go').catch(function () { return null; }); }, ok: function () { return invoke('live_ok').catch(function () { return null; }); }, seen: function () { return invoke('live_seen').catch(function () {}); } };
  P.lastCrash = function () {
    var out = [];
    return invoke('last_crash').then(function (t) { if (t) out.push('Rust: ' + t); }, function () {}).then(function () {
      if (!ANDROID) return null;
      return invoke('plugin:pulse-mobile|crash').then(function (r) {
        if (!r) return;
        if (r.kt) out.push('Kotlin: ' + r.kt);
        var seen = 0; try { seen = +localStorage.getItem('pulse.exitSeen') || 0; } catch (x) {}
        if (r.exit && r.exitAt && r.exitAt > seen) {
          try { localStorage.setItem('pulse.exitSeen', String(r.exitAt)); } catch (x) {}
          if (seen) out.push('Android: ' + r.exit + ' · ' + new Date(r.exitAt).toLocaleString('ru-RU') + (r.pss ? ' · память ' + Math.round(r.pss / 1024) + ' МБ' : ''));
          if (seen && r.exits) out.push('Android, последние закрытия: ' + r.exits);
        }
      }, function () {});
    }).then(function () { return out; });
  };

  // ——— Android: отступы экрана, цвет строки состояния, плеер в шторке и на экране блокировки (plugins/pulse-mobile)
  if (ANDROID) (function () {
    var h = document.documentElement;
    var mob = function (cmd, args) { return invoke('plugin:pulse-mobile|' + cmd, args || {}); };
    h.classList.add('android');
    // строка состояния, полоска жестов, вырез камеры, клавиатура — в CSS-переменные (60-mobile.css: --sat/--sab…)
    var insets = function (t, r, b, l, kb) {
      h.style.setProperty('--a-sat', (t | 0) + 'px'); h.style.setProperty('--a-sar', (r | 0) + 'px');
      h.style.setProperty('--a-sab', (b | 0) + 'px'); h.style.setProperty('--a-sal', (l | 0) + 'px');
      h.style.setProperty('--kb', (kb | 0) + 'px'); h.classList.toggle('kb', (kb | 0) > 80);
    };
    window.__pulseInsets = insets;
    var askIns = function () { mob('state').then(function (s) { if (s) insets(s.top, s.right, s.bottom, s.left, s.kb); }).catch(function (e) { enote('android', 'отступы: ' + e); }); };
    askIns();
    // поворот, смена темы системы, возврат в приложение — отступы сверяются заново (на случай, если Android их не прислал)
    var insT = 0; window.addEventListener('resize', function () { clearTimeout(insT); insT = setTimeout(askIns, 120); });
    document.addEventListener('visibilitychange', function () { if (!document.hidden) askIns(); });
    // значки строки состояния: светлые на тёмной теме, тёмные — на белой
    var dark = null;
    var bars = function () {
      var bg = getComputedStyle(document.querySelector('.app.stu-m .main') || document.body || h).backgroundColor || '';   // в Studio фон свой
      var m = /(\d+)\D+(\d+)\D+(\d+)/.exec(bg); var d = m ? (0.299 * m[1] + 0.587 * m[2] + 0.114 * m[3]) < 140 : true;
      if (h.dataset.sb) d = h.dataset.sb === 'd';   // под часами снимок или открытый плеер — интерфейс знает точнее
      if (d !== dark) { dark = d; mob('bars', { dark: d }).catch(function () {}); }
    };
    try { new MutationObserver(function () { setTimeout(bars, 60); }).observe(h, { attributes: true, attributeFilter: ['class', 'style', 'data-theme', 'data-sb'] }); } catch (e) {}
    window.addEventListener('pulse:bars', function () { setTimeout(bars, 80); });
    setTimeout(bars, 300); setTimeout(bars, 1500);
    // плеер в шторке: интерфейс сообщает о треке через navigator.mediaSession (как в браузере) — пересылаем в службу
    // Android; кнопки из шторки, с экрана блокировки и наушников вызывают те же обработчики, что поставил плеер
    var ms = navigator.mediaSession;
    if (!ms) { ms = {}; try { Object.defineProperty(navigator, 'mediaSession', { value: ms, configurable: true }); } catch (e) {} }
    // 13.12 ГЛАВНАЯ ПРИЧИНА «в шторке ничего не играет»: в WebView Android нет MediaMetadata, и плеер, создавая
    // new MediaMetadata(...), падал внутри try — сведения о треке сюда не приходили, служба получала только «stop».
    // Делаем MediaMetadata сами — то же, что в браузере: title, artist, album, artwork
    if (typeof window.MediaMetadata !== 'function') {
      window.MediaMetadata = function MediaMetadata(o) { o = o || {}; this.title = String(o.title || ''); this.artist = String(o.artist || ''); this.album = String(o.album || ''); this.artwork = [].concat(o.artwork || []); };
    }
    // мини-окно поверх программ и «масштаб под окно» — только на компьютере
    delete P.miniOpen; delete P.setFit; delete P.getFit;
    var H = {}, cur = { title: '', artist: '', album: '', cover: '', playing: false, position: 0, duration: 0, shuffle: false, repeat: 0, liked: false, id: '', hasNext: true, engine: false }, has = false, tm = 0, meta = null, pstate = 'none', extraH = null;
    var send = function () {
      clearTimeout(tm);
      tm = setTimeout(function () {
        if (!has) { mob('stop').catch(function () {}); return; }
        mob('media', cur).catch(function (e) { enote('android', 'шторка: ' + e); });
      }, 80);
    };
    var setAH = typeof ms.setActionHandler === 'function' ? ms.setActionHandler.bind(ms) : null;
    ms.setActionHandler = function (a, f) { H[a] = f; if (setAH) try { setAH(a, f); } catch (e) {} };
    var setPS = typeof ms.setPositionState === 'function' ? ms.setPositionState.bind(ms) : null;
    ms.setPositionState = function (o) {
      if (o && o.duration > 0) { cur.duration = +o.duration || 0; cur.position = Math.max(0, +o.position || 0); send(); }
      if (setPS) try { setPS(o); } catch (e) {}
    };
    try {
      Object.defineProperty(ms, 'metadata', { configurable: true, get: function () { return meta; }, set: function (m) {
        meta = m; has = !!m;
        if (m) {
          cur.title = String(m.title || ''); cur.artist = String(m.artist || ''); cur.album = String(m.album || '');
          var art = [].concat(m.artwork || []), best = '';
          // обложка для шторки и экрана блокировки — самая крупная из предложенных (1000×1000; служба уменьшит до 512)
          var bestN = 0; art.forEach(function (a) { var n = parseInt(String((a && a.sizes) || '').split('x')[0], 10) || 1; if (a && /^(https:|pulsefile:|http:\/\/pulsefile\.localhost\/)/.test(a.src || '') && n >= bestN) { bestN = n; best = a.src; } });
          cur.cover = best;
        }
        send();
      } });
      Object.defineProperty(ms, 'playbackState', { configurable: true, get: function () { return pstate; }, set: function (v) {
        pstate = String(v || 'none'); cur.playing = pstate === 'playing'; if (pstate === 'none') has = false; send();
      } });
    } catch (e) { enote('android', 'mediaSession: ' + e); }
    // 13.12 кнопки «перемешать», «в любимое» и режим повтора (vivo) — в шторке, на экране блокировки, в плеерах оболочек.
    // Интерфейс сообщает их состояние (mediaExtra) и принимает нажатия (onMediaAction)
    P.mediaExtra = function (o) {
      var ch = false;
      ['shuffle', 'repeat', 'liked', 'id', 'hasNext', 'engine'].forEach(function (k) { if (o && o[k] !== undefined && cur[k] !== o[k]) { cur[k] = o[k]; ch = true; } });
      if (ch && has) send();
    };
    P.onMediaAction = function (f) { extraH = typeof f === 'function' ? f : null; };
    // 14.12 уведомления о сообщениях, заявках, Искре и обновлениях (Kotlin: Notifier, Push, Chat).
    // pushCfg — вход в аккаунт Пульса для уведомлений, когда окна нет (ответ из шторки, Firebase); notify — показать
    // уведомление, пока окно живо, но свёрнуто. Нажали на уведомление — Android передаёт, куда перейти (__pulseOpenNotif):
    // «нет» — интерфейс ещё не готов, Android повторит через секунду
    P.pushCfg = function (o) { return mob('pushcfg', o || {}).catch(function (e) { enote('android', 'уведомления: ' + e); return null; }); };
    P.notify = function (o) { return mob('notifyshow', o || {}).catch(function () {}); };
    var openH = null;
    window.__pulseOpenNotif = function (w) { if (!openH) return false; try { openH(w || {}); } catch (e) {} return true; };
    P.onNotifOpen = function (f) { openH = typeof f === 'function' ? f : null; };
    window.__pulseMedia = function (a, v) {
      if (a === 'shuffle' || a === 'like' || a === 'loop') { if (extraH) try { extraH(a, v); } catch (e) {} return; }
      var f = H[a];
      if (a === 'seekto') { if (f) f({ action: 'seekto', seekTime: +v || 0 }); return; }
      if (!f && a === 'play' && H.pause === undefined) return;
      if (f) f({ action: a });
    };
  })();

  window.pulse = P;
})();
