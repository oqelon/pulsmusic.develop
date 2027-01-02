// Service Worker веб-версии Пульса (pulsmusic.ru/web). Хранит только сам интерфейс — файлы этой папки.
// Ответы Яндекса и сервера Пульса, токен и личные данные сюда не попадают; скачанные человеком песни лежат отдельно
// (pulse-off-1), их кладёт и читает сама страница: всё с других адресов
// идёт мимо (браузер делает запрос сам).
//  • страница (index.html) — сначала из сети (новая версия видна сразу), без сети — сохранённая;
//  • файлы интерфейса с ?v=<версия> — из сохранённых: их адрес меняется с каждой версией;
//  • новая версия ставится в фоне и включается по команде страницы ('skip') — когда не играет музыка (boot.js).
var V = 'a04a928f7b65';
var CACHE = 'pulse-web-' + V;
var CORE = ['./', 'index.html', 'app.css?v=' + V, 'app.js?v=' + V, 'pulse-bridge.js?v=' + V, 'boot.js?v=' + V, 'manifest.webmanifest',
  'launch/launch.js', 'launch/mark.bin', 'launch/short.mp3', 'launch/drop2.mp3',   // заставка: без них она секунду ждала сеть на чёрном экране
  'icons/apple-touch-icon.png', 'icons/icon-192.png', 'icons/icon-512.png', 'icons/favicon-64.png'];

self.addEventListener('install', function (e) {
  e.waitUntil(caches.open(CACHE).then(function (c) { return c.addAll(CORE.map(function (u) { return new Request(u, { cache: 'reload' }); })); }));
});
self.addEventListener('activate', function (e) {
  e.waitUntil(caches.keys().then(function (ks) { return Promise.all(ks.filter(function (k) { return /^pulse-web-/.test(k) && k !== CACHE; }).map(function (k) { return caches.delete(k); })); }).then(function () { return self.clients.claim(); }));
});
self.addEventListener('message', function (e) { if (e.data === 'skip') self.skipWaiting(); });

self.addEventListener('fetch', function (e) {
  var r = e.request;
  if (r.method !== 'GET') return;
  var u = new URL(r.url);
  if (u.origin !== self.location.origin || u.pathname.indexOf(new URL('./', self.registration.scope).pathname) !== 0) return;
  // 25.12 обложки скачанных песен: лежат рядом со звуком (bridge/web-bridge.js, P.offline), при обновлении не стираются
  if (/\/off\/c\/\d+$/.test(u.pathname)) { e.respondWith(caches.match(r.url, { cacheName: 'pulse-off-1' }).then(function (m) { return m || new Response('', { status: 404 }); })); return; }
  if (r.mode === 'navigate') {
    e.respondWith(
      Promise.race([
        fetch(r).then(function (res) { if (res && res.ok) { var cp = res.clone(); caches.open(CACHE).then(function (c) { c.put('index.html', cp); }); } return res; }),
        new Promise(function (_, no) { setTimeout(no, 900); }),
      ]).catch(function () { return caches.match('index.html', { cacheName: CACHE }).then(function (m) { return m || fetch(r); }); })
    );
    return;
  }
  e.respondWith(caches.match(r, { cacheName: CACHE }).then(function (m) {
    if (m) return m;
    return fetch(r).then(function (res) {
      // ach3d.js и прочее этой версии, что понадобилось позже, — тоже сохраняем (только успешные ответы своего сайта)
      if (res && res.status === 200 && res.type === 'basic' && (/\/launch\/[\w\/-]+\.(js|bin|css|mp3|webp)$/.test(u.pathname) || /[?&]v=/.test(u.search + '') || /\/ach\/[\w-]+\.webp$/.test(u.pathname))) { var cp = res.clone(); caches.open(CACHE).then(function (c) { c.put(r, cp); }); }
      return res;
    });
  }));
});

// ——— 0.65 уведомления о сообщениях. Сервер присылает только имя и «Новое сообщение» — текст переписки зашифрован,
// его здесь нет. Нажатие на уведомление открывает чат с этим человеком (или переключает уже открытый Пульс).
self.addEventListener('push', function (e) {
  var d = {}; try { d = e.data ? e.data.json() : {}; } catch (x) { d = {}; }
  var at = function (p) { return new URL(p, self.registration.scope).href; };
  e.waitUntil(self.registration.showNotification(d.title || 'Пульс', {
    body: d.body || 'Новое сообщение', tag: d.tag || 'pulse', renotify: true, icon: at('icons/icon-192.png'), badge: at('icons/badge-96.png'),
    data: { peer: d.peer || '' }, timestamp: Date.now(),
  }));
});
self.addEventListener('notificationclick', function (e) {
  e.notification.close();
  var peer = (e.notification.data && e.notification.data.peer) || '';
  var url = new URL(peer ? './?chat=' + encodeURIComponent(peer) : './', self.registration.scope).href;
  e.waitUntil(self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then(function (list) {
    for (var i = 0; i < list.length; i++) {
      var c = list[i];
      if (c.url.indexOf(self.registration.scope) === 0) { c.postMessage({ t: 'open-chat', peer: peer }); return c.focus ? c.focus() : c; }
    }
    return self.clients.openWindow ? self.clients.openWindow(url) : null;
  }));
});
