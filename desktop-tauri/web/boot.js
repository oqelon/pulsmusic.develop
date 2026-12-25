// Веб-версия Пульса: то, что нужно до запуска интерфейса и вокруг него как приложения на экране «Домой».
//  • экран загрузки: белый, если в Пульсе выбрана белая тема; на медленном интернете — подсказка;
//  • Service Worker (sw.js): Пульс открывается сразу и без сети, а новая версия ставится сама — но не посреди песни;
//  • нет интернета — плашка сверху; вернулся — плашка уходит.
(function () {
  'use strict';
  var H = document.documentElement;
  var msg = function (t) { var el = document.getElementById('boot-msg'); if (el) el.textContent = t || ''; };
  // белая тема: светлый экран загрузки и тёмные часы/батарея в строке состояния iPhone (её стиль iOS читает при запуске,
  // поэтому смена темы на ходу дойдёт до строки состояния со следующего запуска)
  try {
    var st = JSON.parse(localStorage.getItem('pulse.settings') || '{}');
    if (st && st.mkLight) {
      H.classList.add('light-boot');
      var tc = document.querySelector('meta[name="theme-color"]'); if (tc) tc.setAttribute('content', '#ffffff');
      var sb = document.querySelector('meta[name="apple-mobile-web-app-status-bar-style"]'); if (sb) sb.setAttribute('content', 'default');
    }
  } catch (e) {}
  // цвет панели браузера — по теме, и когда тему меняют на ходу
  try { new MutationObserver(function () { var tc = document.querySelector('meta[name="theme-color"]'); if (tc) tc.setAttribute('content', H.classList.contains('mkl') ? '#ffffff' : '#0a0a0a'); }).observe(H, { attributes: true, attributeFilter: ['class'] }); } catch (e) {}
  var slow = setTimeout(function () { msg(navigator.onLine === false ? 'Нет интернета — Пульс откроется, как только он появится' : 'Медленный интернет — ещё немного…'); }, 6000);
  var root = document.getElementById('root');
  if (root && window.MutationObserver) new MutationObserver(function (l, o) { if (root.firstChild) { clearTimeout(slow); o.disconnect(); setTimeout(function () { var b = document.getElementById('boot'); if (b) b.remove(); }, 700); } }).observe(root, { childList: true });
  window.addEventListener('error', function (e) { if (root && !root.firstChild && e && /app\.js|pulse-bridge/.test(String(e.filename || ''))) msg('Не получилось запустить Пульс. Обновите страницу'); });

  // ——— играет ли музыка (обновляемся только в тишине)
  var playing = false;
  try {
    var pl = HTMLMediaElement.prototype.play, seen = typeof WeakSet === 'function' ? new WeakSet() : null;
    HTMLMediaElement.prototype.play = function () {
      var a = this;
      if (seen && !seen.has(a)) { seen.add(a); a.addEventListener('playing', function () { playing = true; }); a.addEventListener('pause', function () { playing = false; tryApply(); }); a.addEventListener('ended', function () { playing = false; }); }
      return pl.apply(this, arguments);
    };
  } catch (e) {}

  // ——— нет сети
  var bar = null;
  function net() {
    var off = navigator.onLine === false;
    H.classList.toggle('offline', off);
    if (off && !bar) { bar = document.createElement('div'); bar.className = 'web-offline'; bar.setAttribute('role', 'status'); bar.textContent = 'Нет интернета. Играет то, что на устройстве'; document.body.appendChild(bar); }
    if (!off && bar) { bar.classList.add('out'); var b = bar; bar = null; setTimeout(function () { b.remove(); }, 400); try { window.dispatchEvent(new CustomEvent('pulse:msg', { detail: 'Интернет вернулся' })); } catch (e) {} }
  }
  window.addEventListener('online', net); window.addEventListener('offline', net);
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', net); else net();

  // ——— обновления
  var waiting = null, told = false, reloading = false;
  function tryApply() {
    if (!waiting || playing || reloading || window.__pulseSaving) return;   // и не во время скачивания песен
    reloading = true; waiting.postMessage('skip');
  }
  if ('serviceWorker' in navigator && (location.protocol === 'https:' || /^(localhost|127\.0\.0\.1)$/.test(location.hostname))) {
    navigator.serviceWorker.addEventListener('controllerchange', function () { if (!reloading && !waiting) return; location.reload(); });
    window.addEventListener('load', function () {
      navigator.serviceWorker.register('sw.js', { scope: './' }).then(function (reg) {
        var found = function (w) {
          if (!w) return;
          var ready = function () {
            if (!navigator.serviceWorker.controller) return;   // первый запуск — обновлять нечего
            waiting = w;
            if (!playing && (document.hidden || !root || !root.firstChild)) return tryApply();
            if (!told) { told = true; try { window.dispatchEvent(new CustomEvent('pulse:msg', { detail: 'Вышла новая версия Пульса — включится, когда музыка остановится' })); } catch (e) {} }
            tryApply();
          };
          if (w.state === 'installed') ready(); else w.addEventListener('statechange', function () { if (w.state === 'installed') ready(); });
        };
        found(reg.waiting); reg.addEventListener('updatefound', function () { found(reg.installing); });
        var check = function () { reg.update().catch(function () {}); };
        document.addEventListener('visibilitychange', function () { if (document.hidden) tryApply(); else check(); });
        setInterval(check, 30 * 60 * 1000);
      }).catch(function () {});
    });
  }
})();
