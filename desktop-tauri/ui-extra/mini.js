// 0.63 мини-плеер: пульт к главному окну «Пульса». Состояние — событие pulse-mini { t: { title, artist, cover }, playing, pos, dur };
// команды — pulse-mini-cmd { cmd: hello | prev | toggle | next | open } в главное окно.
(function () {
  var T = window.__TAURI__; if (!T || !T.event) return;
  var ev = T.event, win = T.window && T.window.getCurrentWindow ? T.window.getCurrentWindow() : null;
  var $ = function (id) { return document.getElementById(id); };
  var st = { playing: false, pos: 0, dur: 0, at: 0 };
  var send = function (cmd) { try { (ev.emitTo ? ev.emitTo('main', 'pulse-mini-cmd', { cmd: cmd }) : ev.emit('pulse-mini-cmd', { cmd: cmd })).catch(function () {}); } catch (e) {} };
  var PLAY = '<path d="M8 5v14l11-7z"/>', PAUSE = '<path d="M7 5h4v14H7zM13 5h4v14h-4z"/>';
  function render(s) {
    var t = s && s.t; document.body.classList.toggle('empty', !t);
    $('tt').textContent = t ? t.title || '' : 'Ничего не играет';
    $('ar').textContent = t ? t.artist || '' : '«Пульс»';
    var c = t && t.cover ? String(t.cover) : '';
    if (/Windows/.test(navigator.userAgent) && c.indexOf('pulsefile://') === 0) c = 'http://pulsefile.localhost/' + c.slice(12);   // WebView2 открывает свои схемы только так
    $('cv').style.backgroundImage = /^(https:|data:|pulsefile:|http:\/\/pulsefile\.localhost)/.test(c) ? 'url("' + c.replace(/"/g, '%22') + '")' : '';
    $('pi').innerHTML = s && s.playing ? PAUSE : PLAY;
    $('play').setAttribute('aria-label', s && s.playing ? 'Пауза' : 'Играть');
    st = { playing: !!(s && s.playing), pos: +(s && s.pos) || 0, dur: +(s && s.dur) || 0, at: performance.now() };
  }
  // полоса времени идёт сама между сообщениями
  (function tick() {
    var p = st.pos + (st.playing ? (performance.now() - st.at) / 1000 : 0);
    $('pr').style.width = st.dur > 0 ? Math.min(100, (p / st.dur) * 100) + '%' : '0';
    requestAnimationFrame(tick);
  })();
  ev.listen('pulse-mini', function (e) { render(e.payload); });
  $('prev').onclick = function () { send('prev'); };
  $('play').onclick = function () { send('toggle'); };
  $('next').onclick = function () { send('next'); };
  $('x').onclick = function () { if (win) win.close(); };
  $('m').addEventListener('dblclick', function (e) { if (!e.target.closest('button')) send('open'); });
  document.addEventListener('keydown', function (e) { if (e.code === 'Space') { e.preventDefault(); send('toggle'); } if (e.key === 'Escape' && win) win.close(); });
  render(null); send('hello');
})();
