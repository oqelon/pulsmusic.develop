// window.pulse для веб-версии (pulsmusic.ru/web, PWA на iPhone) — то же, что tauri-bridge.js даёт окну программы,
// чтобы интерфейс Пульса работал без изменений. Отличия от программы:
//  • запросы к Яндекс Музыке — через сервер Пульса (online-server/yaproxy.js): из браузера Яндекс напрямую не пускает
//    (CORS). Сервер ничего не хранит и не пишет в журнал; токен уходит только Яндексу;
//  • звук — обычный <audio> по прямой ссылке Яндекса (MP3/AAC до 320 кбит/с). Без потерь (FLAC) Яндекс отдаёт
//    зашифрованным — расшифровывать его в браузере на телефоне нечем, поэтому в веб-версии только «Высокое»;
//  • своей музыки с диска, записи CD, мини-окна, Discord и обновлений программы здесь нет — страница обновляется сама.
// Токен хранится в этом браузере (localStorage этого сайта), как и в мобильном приложении — на этом устройстве.
(function () {
  'use strict';
  if (window.pulse) return;
  var PROXY = 'https://pulse-online.pulsmusic.workers.dev';
  var ya = PulseYandex;
  var UA = navigator.userAgent || '';
  var IOS = /iPhone|iPad|iPod/.test(UA) || (/Macintosh/.test(UA) && navigator.maxTouchPoints > 1);

  // Safari до 16 не знает AbortSignal.timeout — yandex.js им пользуется в каждом запросе
  if (typeof AbortSignal !== 'undefined' && !AbortSignal.timeout) {
    AbortSignal.timeout = function (ms) { var c = new AbortController(); setTimeout(function () { try { c.abort(new DOMException('Время ожидания истекло', 'TimeoutError')); } catch (e) { c.abort(); } }, ms); return c.signal; };
  }

  // ——— запросы. Яндекс — через посредника (только нужные заголовки: остальные браузер всё равно не даст поставить),
  // прочее (lrclib, справочники DNA) — напрямую: они разрешают запросы со страниц
  var isYa = function (u) { try { return /(^|\.)yandex\.(net|ru)$/.test(new URL(u).hostname); } catch (e) { return false; } };
  function wfetch(u, o) {
    o = o || {};
    if (!isYa(u)) {
      var h0 = {}; var s0 = o.headers || {};
      Object.keys(s0).forEach(function (k) { if (!/^user-agent$/i.test(k)) h0[k] = s0[k]; });
      return fetch(u, { method: o.method || 'GET', headers: h0, body: o.body, signal: o.signal });
    }
    // звук без потерь (get-file-info) приходит зашифрованным — в браузере его не сыграть; сразу обычный путь (MP3 до 320)
    if (/^https:\/\/api\.music\.yandex\.net\/get-file-info/.test(u)) return Promise.reject(new Error('без потерь в веб-версии нет'));
    var h = {}; var src = o.headers || {};
    Object.keys(src).forEach(function (k) { if (/^(authorization|content-type|accept-language)$/i.test(k)) h[k] = src[k]; });
    return fetch(PROXY + '/ya?u=' + encodeURIComponent(u), { method: o.method || 'GET', headers: h, body: o.body, signal: o.signal, credentials: 'omit', cache: 'no-store' })
      .then(function (r) { if (r.status === 404 && r.headers.get('content-type') && !/json/.test(r.headers.get('content-type'))) throw new Error('Сервер Пульса ещё не обновлён для веб-версии'); return r; },
        function (e) { if (e && e.name === 'AbortError') throw e; throw new Error(navigator.onLine === false ? 'Нет интернета' : 'Сервер Пульса не отвечает'); });
  }
  // ссылка на звук: без шифрования — играет как есть; зашифрованная (без потерь) — отказ, и yandex.js сам берёт
  // обычный путь (MP3 до 320 кбит/с), как программа без Плюса
  window.__PULSE_WEB__ = {
    fetch: wfetch,
    yaAdd: function (o) {
      var urls = [].concat((o && o.urls) || []).filter(Boolean);
      if (!urls.length) throw new Error('нет ссылки');
      if (o && o.key) throw new Error('без потерь в веб-версии нет');
      return urls[0];
    },
  };

  // ——— токен: из поля ввода берём сам токен (как в программе)
  var TOK = 'pulse.web.tok';
  function tok(t) {
    var raw = String(t || ''), v = raw;
    var m = raw.match(/access_token=([^&\s#"'<>]+)/);
    if (m) v = m[1];
    else { var k = raw.match(/(?:^|[^A-Za-z0-9_-])((?:y0_|AQAAAA)[A-Za-z0-9_-]{20,})/); if (k) v = k[1]; else v = raw.replace(/\s+/g, ''); }
    try { v = decodeURIComponent(v); } catch (x) {}
    return v;
  }
  function tokOk(v) { return !v || (v.length <= 300 && /^[A-Za-z0-9._-]+$/.test(v)); }
  var token0 = ''; try { token0 = localStorage.getItem(TOK) || ''; } catch (e) {}

  var P = {}; window.pulse = P; // сразу: если что-то ниже упадёт на старом Safari, интерфейс всё равно получит мост и мобильную раскладку
  ['account', 'search', 'chart', 'artist', 'artistInfo', 'album', 'wave', 'waveFeedback', 'stream', 'lyrics', 'landing', 'playlist', 'likes', 'tracksById', 'likeSet'].forEach(function (m) {
    P[m] = function () {
      var args = Array.prototype.slice.call(arguments);
      if (args.length) {
        args[0] = tok(args[0]);
        if (!tokOk(args[0])) {
          if (m === 'account') return Promise.resolve({ ok: true, v: { auth: false, kind: 'bad', error: 'В поле вставлен не токен' }, tokenProblem: 'Токен не подошёл' });
          args[0] = '';
        }
      }
      return Promise.resolve().then(function () { return ya[m].apply(ya, args); })
        .then(function (v) { return { ok: true, v: v, tokenProblem: ya.tokenProblem() }; })
        .catch(function (e) { return { ok: false, error: String((e && e.message) || e) }; });
    };
  });
  // вход не удался не из-за токена — выясняем, где именно: сервер Пульса не обновлён, недоступен или не достаёт до Яндекса.
  // Человек видит точную причину вместо общего «Яндекс не отвечает»
  function diag() {
    return fetch(PROXY + '/ya/ping', { credentials: 'omit', cache: 'no-store', signal: AbortSignal.timeout(12000) }).then(function (r) {
      if (r.status === 404) return 'Сервер Пульса ещё не обновлён для веб-версии — его нужно обновить (deploy-online.bat из нового архива)';
      return r.json().then(function (d) {
        if (!d || !d.ok) return 'Сервер Пульса ответил с ошибкой — попробуйте ещё раз';
        if (!d.ya) return 'Сервер Пульса работает, но Яндекс ему не ответил — попробуйте через минуту';
        if (d.ya >= 500) return 'Яндекс Музыка сейчас отвечает с ошибкой (' + d.ya + ') — попробуйте позже';
        return '';
      });
    }, function () { return navigator.onLine === false ? 'Нет интернета' : 'Сервер Пульса недоступен из этой сети — проверьте интернет или VPN'; });
  }
  var acc0 = P.account;
  P.account = function () {
    var args = arguments;
    // вход не должен «висеть»: через 25 секунд — честная ошибка
    var t = new Promise(function (ok) { setTimeout(function () { ok({ ok: true, v: { auth: false, kind: 'down', error: '' } }); }, 25000); });
    return Promise.race([acc0.apply(null, args), t]).then(function (r) {
      var v = r && r.v;
      if (!r || !r.ok || (v && !v.auth && (v.kind === 'down' || v.kind === 'net'))) {
        return diag().then(function (why) {
          var msg = why || (r && r.ok === false && r.error) || (v && v.error) || 'Яндекс не ответил — попробуйте ещё раз';
          return { ok: true, v: { auth: false, kind: 'down', error: msg }, tokenProblem: '' };
        });
      }
      return r;
    });
  };
  P.diag = diag;
  P.platform = 'web';
  P.isWeb = true;
  P.ios = IOS;
  P.standalone = function () { return !!(navigator.standalone || (window.matchMedia && matchMedia('(display-mode: standalone)').matches)); };
  P.proxy = PROXY;
  P.initialToken = token0;
  P.saveToken = function (t) { var v = tok(t); if (!tokOk(v)) return Promise.resolve(false); try { if (v) localStorage.setItem(TOK, v); else localStorage.removeItem(TOK); } catch (e) { return Promise.resolve(false); } return Promise.resolve(true); };
  // вход по коду: ya.ru/device (см. yaproxy.js)
  P.loginStart = function () {
    return fetch(PROXY + '/ya/login/start', { method: 'POST', credentials: 'omit' }).then(function (r) { return r.json(); })
      .catch(function () { return { ok: false, error: navigator.onLine === false ? 'Нет интернета' : 'Сервер Пульса не отвечает' }; });
  };
  P.loginPoll = function (d) {
    return fetch(PROXY + '/ya/login/poll', { method: 'POST', credentials: 'omit', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ d: String(d || '') }) })
      .then(function (r) { return r.json(); }).catch(function () { return { ok: false, wait: true }; });
  };

  P.version = function () { return Promise.resolve({ version: (window.__PULSE_WEB_VER__ || '') + ' (веб)', web: true }); };
  P.openExternal = function (u) {
    u = String(u || ''); if (!/^https:\/\//i.test(u)) return Promise.resolve(false);
    // QA 20.12: с флагом 'noopener' window.open по стандарту всегда возвращает null — и запасной путь уводил саму вкладку
    // Пульса на внешний сайт (вкладка открывалась, а приложение пропадало). Теперь: новая вкладка без связи с нашей,
    // а если браузер её не дал — ссылка с target=_blank; саму страницу Пульса не трогаем никогда.
    var w = null; try { w = window.open(u, '_blank'); } catch (e) {}
    if (w) { try { w.opener = null; } catch (e) {} return Promise.resolve(true); }
    try { var a = document.createElement('a'); a.href = u; a.target = '_blank'; a.rel = 'noopener noreferrer'; document.body.appendChild(a); a.click(); a.remove(); return Promise.resolve(true); } catch (e) { return Promise.resolve(false); }
  };
  P.yaFmt = function () { return Promise.resolve(null); };
  // «Во весь экран» нет: на iPhone страница и так на весь экран (с экрана «Домой»), а кнопка ничего бы не делала
  P.setFit = function () {}; P.getFit = function () { return false; }; P.fitZoom = function () { return 1; };
  P.miniOpen = function () { return Promise.resolve({ ok: false, error: 'В веб-версии мини-плеер — внизу экрана' }); };
  P.miniState = function () {}; P.onMiniCmd = function () { return function () {}; }; P.showMain = function () {};
  // ключи аккаунта Пульса (друзья, чаты): в этом браузере
  var SK = 'pulse.web.social';
  P.socialGet = function () { try { return Promise.resolve(JSON.parse(localStorage.getItem(SK) || '{}')); } catch (e) { return Promise.resolve({}); } };
  P.socialSet = function (p) { return P.socialGet().then(function (o) { var n = Object.assign({}, o, p || {}); Object.keys(n).forEach(function (k) { if (n[k] == null) delete n[k]; }); try { localStorage.setItem(SK, JSON.stringify(n)); } catch (e) {} return n; }); };
  P.socialOld = function () { return Promise.resolve(null); };
  var no = function (v) { return function () { return Promise.resolve(v); }; };
  P.local = { list: no([]), pick: no(0), pickFiles: no(0), drop: no(0), remove: no(false), rescan: no(0), hide: no(false), unhide: no(false), reveal: no(false), onChange: function () { return function () {}; }, onProgress: function () { return function () {}; } };
  var updNo = function () { return Promise.resolve({ ok: false, error: 'Веб-версия обновляется сама' }); };
  P.update = { check: updNo, install: updNo, prepare: updNo, restart: function () { location.reload(); return Promise.resolve(); }, ready: no(null), onProgress: function () { return function () {}; } };
  P.discord = { enable: no('off'), set: no('off'), state: no('off'), onState: function () { return function () {}; } };
  P.openDevTools = no({ ok: false }); P.devUnlock = function () { return Promise.reject(new Error('нет в веб-версии')); };
  P.online = function () { return fetch(PROXY + '/online', { credentials: 'omit' }).then(function (r) { return r.json(); }).catch(function () { return { ok: false, error: 'Нет ответа' }; }); };
  P.perf = no({ web: true }); P.perfSlow = no(false); P.perfUnsafe = no(false);
  P.relaunch = function () { location.reload(); return Promise.resolve(); };
  // эквалайзер и живой фон подключаются к звуку через Web Audio — на iPhone так звук замолкает при блокировке экрана,
  // поэтому в веб-версии звук всегда идёт напрямую
  P.audioCors = no(false);
  P.onPower = function () { return function () {}; };
  var cdNo = function () { return Promise.resolve({ ok: false, error: 'Запись дисков есть только в программе для компьютера' }); };
  P.cd = { drives: no([]), begin: cdNo, put: cdNo, burn: cdNo, eject: cdNo, cancel: cdNo, onProgress: function () { return function () {}; }, pickFiles: cdNo, pickFolder: cdNo, addFiles: cdNo, pickOut: cdNo, piece: cdNo, wavOpen: cdNo, wavWrite: cdNo, wavFinish: cdNo, wavAbort: cdNo, reveal: cdNo };
  P.onAiStatus = function () { return function () {}; };
  P.aiStatus = no(null);

  // похожие треки и станции настроения — как в программе (tauri-bridge.js), через того же посредника
  function ymTrack(t) {
    if (!t || t.available === false || !t.title) return null;
    var al = (t.albums || [])[0]; var cov = function (u, s) { return u ? 'https://' + String(u).replace('%%', s || '400x400') : ''; };
    return { id: String(t.id), title: t.title + (t.version ? ' (' + t.version + ')' : ''), artist: (t.artists || []).map(function (a) { return a.name; }).filter(Boolean).join(', '),
      artists: (t.artists || []).map(function (a) { return { id: String(a.id), name: a.name }; }), album: al ? { id: String(al.id), title: al.title, year: al.year } : null,
      cover: cov(t.coverUri || (al && al.coverUri)), coverBig: cov(t.coverUri || (al && al.coverUri), '1000x1000'), dur: Math.round((t.durationMs || 0) / 1000),
      explicit: t.contentWarning === 'explicit', genre: (al && al.genre) || '',
      lyrics: t.lyricsInfo ? (t.lyricsInfo.hasAvailableSyncLyrics ? 2 : t.lyricsInfo.hasAvailableTextLyrics ? 1 : 0) : null };
  }
  function yaJson(path, t) {
    var h = { 'Accept-Language': 'ru' }; if (t) h.Authorization = 'OAuth ' + t;
    return wfetch('https://api.music.yandex.net' + path, { method: 'GET', headers: h }).then(function (r) {
      return r.text().then(function (x) { if (!r.ok) throw new Error('Яндекс ответил ' + r.status); return (JSON.parse(x) || {}).result; });
    });
  }
  P.similarTracks = function (token, id) {
    var t = tok(token); if (!tokOk(t)) t = '';
    if (!/^\d+$/.test(String(id || ''))) return Promise.resolve({ ok: false, error: 'не трек Яндекса' });
    return yaJson('/tracks/' + id + '/similar', t).then(function (res) { return { ok: true, v: ((res || {}).similarTracks || []).map(ymTrack).filter(Boolean) }; },
      function (e) { return { ok: false, error: String((e && e.message) || e).slice(0, 200) }; });
  };
  var moodTags = { calm: [/^calm/, /relax/, /^dream/, /спокой/i], sad: [/^sad/, /lonel/, /грус/i], active: [/^energ/, /^active/, /^power/, /бодр|энерг/i], fun: [/^happy/, /^fun/, /^party/, /весел|весёл/i] };
  var stList = null, stAt = 0;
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
  // DNA: открытые справочники — напрямую (они разрешают запросы со страниц)
  var WEB_OK = /^https:\/\/(musicbrainz\.org|coverartarchive\.org|ru\.wikipedia\.org|en\.wikipedia\.org|www\.wikidata\.org|commons\.wikimedia\.org)\//;
  P.web = function (u) {
    u = String(u || '');
    if (!WEB_OK.test(u)) return Promise.resolve({ ok: false, error: 'адрес не из списка DNA' });
    if (/wikipedia\.org\/w\/api\.php|wikidata\.org\/w\/api\.php|commons\.wikimedia\.org\/w\/api\.php/.test(u) && !/[?&]origin=/.test(u)) u += (u.indexOf('?') < 0 ? '?' : '&') + 'origin=*';
    return fetch(u, { method: 'GET', headers: { Accept: 'application/json' }, credentials: 'omit' }).then(function (r) {
      return r.text().then(function (t) { return { ok: r.status >= 200 && r.status < 300, status: r.status, text: t, retry: r.headers.get('retry-after') || '' }; });
    }, function (e) { return { ok: false, status: 0, error: String((e && e.message) || e).slice(0, 200) }; });
  };
  // «Поделиться картинкой»: обложка — данными (через посредника, иначе холст нельзя сохранить);
  // готовая картинка — в меню «Поделиться» iPhone (там «Сохранить изображение»), иначе — скачать файлом
  P.coverData = function (u) {
    u = String(u || '');
    if (!/^https:\/\/[a-z0-9.-]+\.yandex\.net\//.test(u)) return Promise.resolve('');
    return wfetch(u, { method: 'GET' }).then(function (r) {
      if (!r.ok) return '';
      return r.blob().then(function (b) { return new Promise(function (res) { var fr = new FileReader(); fr.onload = function () { res(String(fr.result || '')); }; fr.onerror = function () { res(''); }; fr.readAsDataURL(b); }); });
    }).catch(function () { return ''; });
  };
  P.saveImage = function (name, bytes) {
    name = String(name || 'pulse.jpg').replace(/[\\/:*?"<>|]+/g, ' ').slice(0, 120) || 'pulse.jpg';
    var blob = new Blob([bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes || [])], { type: 'image/jpeg' });
    try {
      var f = new File([blob], name, { type: 'image/jpeg' });
      if (navigator.canShare && navigator.canShare({ files: [f] })) return navigator.share({ files: [f] }).then(function () { return { ok: true }; }, function (e) { return { ok: false, error: e && e.name === 'AbortError' ? '' : 'Не получилось поделиться' }; });
    } catch (e) {}
    var a = document.createElement('a'); a.href = URL.createObjectURL(blob); a.download = name; document.body.appendChild(a); a.click(); setTimeout(function () { URL.revokeObjectURL(a.href); a.remove(); }, 4000);
    return Promise.resolve({ ok: true });
  };

  // ——— 25.12 песни без интернета. Те же команды, что у движка программы (offline.rs): список, скачать, удалить, остановить.
  // Звук и обложка лежат в Cache Storage этого сайта, сведения о песне — в IndexedDB. Играет песня из памяти телефона
  // по адресу blob: — он работает и без сети, и с погашенным экраном. Обложку отдаёт sw.js (off/c/<номер>).
  // Прослушанное сохраняет интерфейс (services/offline.js, useKeep); сколько ему места — off_cfg: лишнее уходит, начиная с давнего.
  (function () {
    if (!window.caches || !window.indexedDB || !window.isSecureContext) return;
    var BOX = 'pulse-off-1', subs = [], gen = 0, ctl = null, direct = true, urls = new Map();
    var at = function (k, id) { return new URL('off/' + k + '/' + id, location.origin + location.pathname.replace(/[^/]*$/, '')).href; };
    var dbp = null;
    function db() {
      if (!dbp) { dbp = new Promise(function (ok, no) { var q = indexedDB.open('pulse-off', 1); q.onupgradeneeded = function () { q.result.createObjectStore('m'); }; q.onsuccess = function () { q.result.onclose = q.result.onversionchange = function () { try { q.result.close(); } catch (e) {} dbp = null; }; ok(q.result); }; q.onerror = function () { no(q.error); }; }); dbp.catch(function () { dbp = null; }); }
      return dbp;
    }
    function tx(mode, f) { return db().then(function (d) { return new Promise(function (ok, no) { var t = d.transaction('m', mode), r = f(t.objectStore('m')); t.oncomplete = function () { ok(r && r.result); }; t.onerror = t.onabort = function () { no(t.error || new Error('место на устройстве закончилось')); }; }); }); }
    var put = function (id, v) { return tx('readwrite', function (s) { return s.put(v, id); }); };
    var full = function (e) { return /quota/i.test(String((e && e.name) || '') + String((e && e.message) || '')) ? new Error('место на устройстве закончилось') : e; };
    function list() {
      return Promise.all([db().then(function (d) { return new Promise(function (ok, no) { var o = {}, q = d.transaction('m').objectStore('m').openCursor(); q.onsuccess = function () { var c = q.result; if (!c) return ok(o); o[c.key] = c.value; c.continue(); }; q.onerror = function () { no(q.error); }; }); }),
        caches.open(BOX).then(function (c) { return c.keys(); })]).then(function (r) {
        var o = r[0], have = {}; r[1].forEach(function (q) { var m = q.url.match(/\/off\/a\/(\d+)$/); if (m) have[m[1]] = 1; });
        // телефон мог сам освободить место: чего на самом деле нет, того нет и в списке
        Object.keys(o).forEach(function (k) { if (!have[k]) { delete o[k]; tx('readwrite', function (s) { return s.delete(k); }).catch(function () {}); } });
        return o;
      });
    }
    // Файл: сначала прямо у Яндекса, а если он не разрешает странице читать файл — через сервер Пульса
    function get(u, sig) {
      var via = function () { return fetch(PROXY + '/ya?u=' + encodeURIComponent(u), { credentials: 'omit', cache: 'no-store', signal: sig }); };
      if (!direct) return via();
      return fetch(u, { credentials: 'omit', cache: 'no-store', signal: sig, referrerPolicy: 'no-referrer' }).then(function (r) { if (!r.ok) return via(); return r; }, function (e) { if (e && e.name === 'AbortError') throw e; if (navigator.onLine === false) throw new Error('Нет интернета'); direct = false; return via(); });
    }
    function save(a) {
      var id = String(a.id || ''); if (!/^\d+$/.test(id)) return Promise.reject(new Error('не песня Яндекса'));
      var my = gen, C = new AbortController(); ctl = C; var last = Date.now(), dead = setInterval(function () { if (Date.now() - last > 25000) C.abort(); }, 3000);
      var stop = function () { if (my !== gen) throw new Error('остановлено'); };
      return get(a.url, C.signal).then(function (r) {
        stop(); if (!r.ok) throw new Error('Яндекс ответил ' + r.status);
        var type = r.headers.get('content-type') || ''; if (/json|html|xml/.test(type)) throw new Error('вместо звука пришёл ответ сервера');
        var need = +(r.headers.get('content-length') || r.headers.get('x-size') || 0), guess = (a.kbps || 0) * 125 * ((a.meta && a.meta.dur) || 0), n = 0, parts = [];
        if (r.headers.get('content-encoding')) need = 0;
        var tell = function () { var f = need || guess; if (f) subs.forEach(function (s) { s([id, Math.min(0.99, n / f)]); }); };
        var body = r.body && r.body.getReader ? (function () { var rd = r.body.getReader(); var step = function () { return rd.read().then(function (x) { if (my !== gen) { try { rd.cancel(); } catch (e) {} stop(); } if (x.done) return; last = Date.now(); parts.push(x.value); n += x.value.length; tell(); return step(); }); }; return step(); })() : r.arrayBuffer().then(function (b) { parts = [b]; n = b.byteLength; });
        return body.then(function () {
          stop(); // оборванный файл не храним: он замолчал бы посреди песни
          if (n < 20000 || (need && n < need) || (guess && n < guess * 0.8)) throw new Error('загрузка оборвалась');
          var mime = /aac|mp4|m4a/i.test(String(a.codec || '') + type) ? (/aac/i.test(type) ? 'audio/aac' : 'audio/mp4') : 'audio/mpeg';
          return { blob: new Blob(parts, { type: mime }), mime: mime, n: n };
        });
      }).then(function (f) {
        clearInterval(dead);
        return caches.open(BOX).then(function (c) {
          var pic = a.cover && /^https:/.test(a.cover) ? get(a.cover).then(function (r) { return r.ok && /^image\//.test(r.headers.get('content-type') || '') ? r.blob() : null; }).then(function (b) { return b ? c.put(at('c', id), new Response(b, { headers: { 'content-type': b.type || 'image/jpeg' } })).then(function () { return true; }) : false; }).catch(function () { return false; }) : Promise.resolve(false);
          return c.put(at('a', id), new Response(f.blob, { headers: { 'content-type': f.mime, 'content-length': String(f.n) } })).then(function () { return pic; }).then(function (art) {
            stop(); var v = { size: f.n, mime: f.mime, codec: a.codec || 'mp3', pin: !!a.pin, used: Math.floor(Date.now() / 1000), q: a.q || '', meta: a.meta || null, art: art }; return put(id, v).then(function () { return v; });
          });
        });
      }).catch(function (e) { clearInterval(dead); if (my !== gen) e = new Error('остановлено'); return del([id]).then(function () { throw full(e); }); });
    }
    function del(ids) {
      return caches.open(BOX).then(function (c) { return Promise.all(ids.map(function (id) { id = String(id); var u = urls.get(id); if (u) { urls.delete(id); setTimeout(function () { URL.revokeObjectURL(u); }, 600000); } return Promise.all([c.delete(at('a', id)), c.delete(at('c', id)), tx('readwrite', function (s) { return s.delete(id); })]).catch(function () {}); })); });
    }
    var CMD = {
      off_list: list, off_cfg: function (a) { return list().then(function (o) { var k = Object.keys(o).filter(function (x) { return !o[x].pin; }).sort(function (x, y) { return (o[y].used || 0) - (o[x].used || 0); }), n = 0, out = []; k.forEach(function (x) { n += o[x].size || 0; if (n > (a.limit || 0)) out.push(x); }); return out.length ? del(out).then(function () { return out; }) : out; }); }, off_del: function (a) { return del(a.ids || []); },
      off_stop: function () { gen++; if (ctl) try { ctl.abort(); } catch (e) {} return Promise.resolve(); },
      off_save: function (a) { try { if (navigator.storage && navigator.storage.persist) navigator.storage.persist().catch(function () {}); } catch (e) {} return save(a); },
      off_pin: function (a) { return list().then(function (o) { return Promise.all((a.ids || []).map(function (id) { var v = o[id]; if (!v) return null; v.pin = !!a.on; return put(String(id), v); })); }); },
    };
    P.offline = {
      ios: IOS,
      invoke: function (c, a) { return CMD[c] ? CMD[c](a || {}) : Promise.reject(new Error('нет команды ' + c)); },
      onProgress: function (f) { subs.push(f); return function () { subs = subs.filter(function (x) { return x !== f; }); }; },
      art: function (id) { return at('c', id); },
      /** адрес песни в памяти телефона; '' — файла нет. Держим последние восемь: очередь и плавный переход */
      url: function (id) {
        id = String(id); var u = urls.get(id); if (u) { urls.delete(id); urls.set(id, u); return Promise.resolve(u); }
        return caches.open(BOX).then(function (c) { return c.match(at('a', id)); }).then(function (r) { return r ? r.blob() : null; }).then(function (b) {
          if (!b || !b.size) return ''; u = URL.createObjectURL(b); urls.set(id, u);
          while (urls.size > 8) { var k = urls.keys().next().value; URL.revokeObjectURL(urls.get(k)); urls.delete(k); }
          tx('readwrite', function (s) { var g = s.get(id); g.onsuccess = function () { if (g.result) { g.result.used = Math.floor(Date.now() / 1000); s.put(g.result, id); } }; }).catch(function () {});
          return u;
        }).catch(function () { return ''; });
      },
    };
  })();

  // ——— касания. Долгое нажатие открывает то же меню, что правая кнопка мыши на компьютере (у трека, альбома…):
  // Safari на iPhone само событие contextmenu не присылает. Системное меню текста при этом не мешает — в полях ввода
  // и выделяемом тексте долгое нажатие работает как обычно.
  (function () {
    var t0 = 0, tm = 0, x0 = 0, y0 = 0, target = null, fired = false;
    var clear = function () { clearTimeout(tm); tm = 0; target = null; };
    document.addEventListener('touchstart', function (e) {
      if (e.touches.length !== 1) return clear();
      var el = e.target; if (el && el.closest && el.closest('input, textarea, [contenteditable="true"], .no-lp')) return;
      var t = e.touches[0]; x0 = t.clientX; y0 = t.clientY; target = el; fired = false; t0 = Date.now();
      clearTimeout(tm);
      tm = setTimeout(function () {
        if (!target || document.documentElement.classList.contains('q-dragging')) return;   // строку уже взяли для перестановки (ui/reorder.js) — меню не нужно
        fired = true;
        try { if (navigator.vibrate) navigator.vibrate(8); } catch (x) {}
        var ev = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: x0, clientY: y0, button: 2 });
        target.dispatchEvent(ev);
      }, 480);
    }, { passive: true });
    document.addEventListener('touchmove', function (e) { var t = e.touches[0]; if (t && (Math.abs(t.clientX - x0) > 8 || Math.abs(t.clientY - y0) > 8)) clear(); }, { passive: true });
    document.addEventListener('touchend', function (e) { if (fired) { e.preventDefault(); } clear(); }, { passive: false });
    document.addEventListener('touchcancel', clear, { passive: true });
    // после долгого нажатия не открывать то, на что нажали (обычный «клик» после отпускания)
    document.addEventListener('click', function (e) { if (fired && Date.now() - t0 < 2500) { e.preventDefault(); e.stopPropagation(); fired = false; } }, true);
  })();

  window.pulse = P;
})();
