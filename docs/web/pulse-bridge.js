window.__PULSE_WEB_VER__ = "0.90.19";
// Маленькая замена того, что yandex.js брал из Node.js, — чтобы тот же самый файл работал в окне Tauri без изменений:
//  • crypto: createHash('md5') (подпись ссылки на MP3) и createHmac('sha256', ключ) (подпись get-file-info и текста);
//    обе — синхронные, как в Node, на чистом JavaScript (в браузерном WebCrypto нет MD5 и нет синхронных вызовов);
//  • fetch: запросы идут через tauri-plugin-http (из программы, без ограничений CORS; адреса — только разрешённые).
// Здесь нет ни ключей, ни токенов: соль и ключ подписи — те же открытые константы, что и в yandex.js.
/* eslint-disable no-bitwise */
var PulseShims = (function () {
  'use strict';
  function utf8(s) { return new TextEncoder().encode(String(s)); }
  function concat(a, b) { var o = new Uint8Array(a.length + b.length); o.set(a, 0); o.set(b, a.length); return o; }
  function hex(b) { var s = ''; for (var i = 0; i < b.length; i++) s += (b[i] < 16 ? '0' : '') + b[i].toString(16); return s; }
  function b64(b) { var s = ''; for (var i = 0; i < b.length; i++) s += String.fromCharCode(b[i]); return btoa(s); }

  // ——— SHA-256 (FIPS 180-4)
  var K = new Uint32Array([0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2]);
  function sha256(msg) {
    var l = msg.length, n = ((l + 9 + 63) >> 6) << 6, p = new Uint8Array(n);
    p.set(msg); p[l] = 0x80;
    var bits = l * 8; for (var i = 0; i < 8; i++) p[n - 1 - i] = (i < 4 ? (bits >>> (8 * i)) : Math.floor(bits / 4294967296) >>> (8 * (i - 4))) & 255;
    var H = new Uint32Array([0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]), W = new Uint32Array(64);
    var r = function (x, k) { return (x >>> k) | (x << (32 - k)); };
    for (var o = 0; o < n; o += 64) {
      for (var t = 0; t < 16; t++) W[t] = (p[o + 4 * t] << 24) | (p[o + 4 * t + 1] << 16) | (p[o + 4 * t + 2] << 8) | p[o + 4 * t + 3];
      for (t = 16; t < 64; t++) { var s0 = r(W[t - 15], 7) ^ r(W[t - 15], 18) ^ (W[t - 15] >>> 3), s1 = r(W[t - 2], 17) ^ r(W[t - 2], 19) ^ (W[t - 2] >>> 10); W[t] = (W[t - 16] + s0 + W[t - 7] + s1) | 0; }
      var a = H[0], b = H[1], c = H[2], d = H[3], e = H[4], f = H[5], g = H[6], h = H[7];
      for (t = 0; t < 64; t++) {
        var S1 = r(e, 6) ^ r(e, 11) ^ r(e, 25), ch = (e & f) ^ (~e & g), t1 = (h + S1 + ch + K[t] + W[t]) | 0;
        var S0 = r(a, 2) ^ r(a, 13) ^ r(a, 22), mj = (a & b) ^ (a & c) ^ (b & c), t2 = (S0 + mj) | 0;
        h = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
      }
      H[0] += a; H[1] += b; H[2] += c; H[3] += d; H[4] += e; H[5] += f; H[6] += g; H[7] += h;
    }
    var out = new Uint8Array(32); for (i = 0; i < 8; i++) { out[4 * i] = H[i] >>> 24; out[4 * i + 1] = H[i] >>> 16; out[4 * i + 2] = H[i] >>> 8; out[4 * i + 3] = H[i]; }
    return out;
  }
  function hmac256(key, msg) {
    if (key.length > 64) key = sha256(key);
    var k = new Uint8Array(64); k.set(key);
    var ip = new Uint8Array(64), op = new Uint8Array(64); for (var i = 0; i < 64; i++) { ip[i] = k[i] ^ 0x36; op[i] = k[i] ^ 0x5c; }
    return sha256(concat(op, sha256(concat(ip, msg))));
  }

  // ——— MD5 (RFC 1321)
  var S = [7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21];
  var T = new Uint32Array(64); for (var q = 0; q < 64; q++) T[q] = Math.floor(Math.abs(Math.sin(q + 1)) * 4294967296);
  function md5(msg) {
    var l = msg.length, n = ((l + 9 + 63) >> 6) << 6, p = new Uint8Array(n);
    p.set(msg); p[l] = 0x80;
    var bits = l * 8; for (var i = 0; i < 8; i++) p[n - 8 + i] = (i < 4 ? (bits >>> (8 * i)) : Math.floor(bits / 4294967296) >>> (8 * (i - 4))) & 255;
    var a0 = 0x67452301, b0 = 0xefcdab89, c0 = 0x98badcfe, d0 = 0x10325476, M = new Uint32Array(16);
    for (var o = 0; o < n; o += 64) {
      for (var j = 0; j < 16; j++) M[j] = p[o + 4 * j] | (p[o + 4 * j + 1] << 8) | (p[o + 4 * j + 2] << 16) | (p[o + 4 * j + 3] << 24);
      var A = a0, B = b0, C = c0, D = d0;
      for (i = 0; i < 64; i++) {
        var F, g;
        if (i < 16) { F = (B & C) | (~B & D); g = i; } else if (i < 32) { F = (D & B) | (~D & C); g = (5 * i + 1) % 16; } else if (i < 48) { F = B ^ C ^ D; g = (3 * i + 5) % 16; } else { F = C ^ (B | ~D); g = (7 * i) % 16; }
        F = (F + A + T[i] + M[g]) | 0; A = D; D = C; C = B; B = (B + ((F << S[i]) | (F >>> (32 - S[i])))) | 0;
      }
      a0 = (a0 + A) | 0; b0 = (b0 + B) | 0; c0 = (c0 + C) | 0; d0 = (d0 + D) | 0;
    }
    var out = new Uint8Array(16), w = [a0, b0, c0, d0];
    for (i = 0; i < 4; i++) for (j = 0; j < 4; j++) out[4 * i + j] = (w[i] >>> (8 * j)) & 255;
    return out;
  }

  function digester(fn) {
    var parts = new Uint8Array(0);
    var h = { update: function (s) { parts = concat(parts, typeof s === 'string' ? utf8(s) : new Uint8Array(s)); return h; },
      digest: function (enc) { var d = fn(parts); return enc === 'hex' ? hex(d) : enc === 'base64' ? b64(d) : d; } };
    return h;
  }
  var crypto = {
    createHash: function (alg) { if (String(alg).toLowerCase() !== 'md5') throw new Error('нет ' + alg); return digester(md5); },
    createHmac: function (alg, key) { if (String(alg).toLowerCase() !== 'sha256') throw new Error('нет ' + alg); var k = typeof key === 'string' ? utf8(key) : new Uint8Array(key); return digester(function (m) { return hmac256(k, m); }); },
  };
  return { crypto: crypto, _sha256: sha256, _md5: md5 };
})();
if (typeof module !== 'undefined') module.exports = PulseShims;

// ---- yandex.js (выпущенный файл, Node-части заменены — см. build-web.mjs) ----
var PulseYandex = (function () {
const fetch = (u, o) => window.__PULSE_WEB__.fetch(u, o);
// Пульс для Windows — клиент Яндекс Музыки (работает в главном процессе Electron, на Node.js).
// Тот же неофициальный API, что и у библиотеки MarshalX/yandex-music-api (её использует сервер телефонной версии),
// только переписанный на JavaScript — поэтому на компьютере отдельный сервер не нужен.
// Токен пользователя хранится только на этом компьютере и уходит только на api.music.yandex.net.
'use strict';
const crypto = PulseShims.crypto;

const BASE = 'https://api.music.yandex.net';
const SIGN_SALT = 'XGRlBW9FXlekgbPrRHuSiA';   // соль подписи ссылки на mp3 (как в yandex_music/download_info.py)
const LYR_KEY = 'p93jhgh689SBReK6ghtw62';      // ключ подписи запроса текста (как в yandex_music/utils/sign_request.py)
const HEAD = { 'X-Yandex-Music-Client': 'YandexMusicAndroid/24023621', 'Accept-Language': 'ru', 'User-Agent': 'Yandex-Music-API' };

let tokenBad = '';
let hasPlus = null;   // есть ли Яндекс Плюс (узнаём из account) — без него звук без потерь не приходит
const ys = { add: (o) => window.__PULSE_WEB__.yaAdd(o) };   // причина, если токен не подошёл (видно в настройках)

const clean = (t) => {
  t = String(t || '').trim();
  if (t.includes('access_token=')) t = t.split('access_token=')[1];
  return t.split('&')[0].trim();
};

// токен уходит только на серверы Яндекса — даже если какой-то ответ подсунет ссылку на чужой сайт
const yandexHost = (u) => { try { const h = new URL(u).hostname; return /(^|\.)yandex\.(net|ru|com)$/.test(h); } catch { return false; } };
const tidy = (v) => { if (!v || typeof v !== "object") return v; if (Array.isArray(v)) return v.filter((x) => x != null).map(tidy); for (const k in v) v[k] = tidy(v[k]); return v; };
const vlink = (u) => { u = String(u || '').trim(); if (!u) return ''; if (u.startsWith('//')) u = 'https:' + u; else if (!/^[a-z]+:/i.test(u)) u = 'https://' + u; return u.replace(/^http:/i, 'https:').replace(/^(?!https:).*$/i, ''); };
async function raw(path, token, opt = {}) {
  if (token && path.startsWith('http') && !yandexHost(path)) token = '';
  const headers = { ...HEAD };
  if (token) headers.Authorization = 'OAuth ' + token;
  if (opt.form) headers['Content-Type'] = 'application/x-www-form-urlencoded';
  if (opt.json) headers['Content-Type'] = 'application/json';
  const r = await fetch(path.startsWith('http') ? path : BASE + path, {
    method: opt.method || 'GET', headers, body: opt.form ? new URLSearchParams(opt.form).toString() : opt.json ? JSON.stringify(opt.json) : undefined,
    signal: AbortSignal.timeout(opt.timeout || 15000),
  });
  const text = await r.text();
  if (opt.text) { if (!r.ok) throw Object.assign(new Error('HTTP ' + r.status), { status: r.status }); return text; }
  let d = null; try { d = JSON.parse(text); } catch { /* не JSON */ }
  if (!r.ok) {
    const e = new Error((d && d.error && (d.error.message || d.error.name)) || 'Яндекс ответил ' + r.status);
    e.status = r.status; throw e;
  }
  return d ? tidy(d.result) : null;
}

// запрос с токеном; если токен не подошёл (401/403) — повторяем без него, приложение продолжает работать
let waveCfgKey = '', waveStarted = false, waveBatch = '';   // состояние «Моей волны»
async function ym(path, token, opt) {
  token = clean(token);
  if (!token) return raw(path, '', opt);
  try { const v = await raw(path, token, opt); tokenBad = ''; return v; }
  catch (e) {
    if (e.status === 401 || e.status === 403) { tokenBad = 'Токен не подошёл (' + e.status + '). Работаю без входа — 30-секундные фрагменты'; return raw(path, '', opt); }
    throw e;
  }
}

// ---------- перевод в простой вид для интерфейса ----------
const cover = (u, s = '400x400') => (u ? 'https://' + String(u).replace('%%', s) : '');
function track(t) {
  if (!t || t.available === false || !t.title) return null;
  const al = (t.albums || [])[0];
  return {
    id: String(t.id),
    title: t.title + (t.version ? ' (' + t.version + ')' : ''),
    artist: (t.artists || []).map((a) => a.name).filter(Boolean).join(', '),
    artists: (t.artists || []).map((a) => ({ id: String(a.id), name: a.name })),
    album: al ? { id: String(al.id), title: al.title, year: al.year } : null,
    cover: cover(t.coverUri || (al && al.coverUri)),
    coverBig: cover(t.coverUri || (al && al.coverUri), '1000x1000'),
    dur: Math.round((t.durationMs || 0) / 1000),
    explicit: t.contentWarning === 'explicit',
    genre: (al && al.genre) || '',
    // есть ли у трека текст: 2 — живой (строки с таймкодами), 1 — только текст, 0 — нет, null — Яндекс не сказал
    lyrics: t.lyricsInfo ? (t.lyricsInfo.hasAvailableSyncLyrics ? 2 : t.lyricsInfo.hasAvailableTextLyrics ? 1 : 0) : null,
  };
}
// новый способ получить звук (так же делает приложение Яндекс Музыки): подписанный запрос get-file-info.
// Подпись — HMAC-SHA256 тем же ключом, что и у запроса текста (LYR_KEY), от склеенных параметров без запятых.
const CODECS = ['flac', 'flac-mp4', 'mp3', 'aac', 'he-aac', 'aac-mp4', 'he-aac-mp4'];
async function fileInfo(token, id, q) {
  const p = { ts: Math.floor(Date.now() / 1000), trackId: String(id).split(':')[0], quality: q, codecs: CODECS.join(','), transports: 'encraw' };
  const sign = crypto.createHmac('sha256', LYR_KEY).update(Object.values(p).join('').replace(/,/g, '')).digest('base64').slice(0, -1);
  const qs = new URLSearchParams({ ...p, sign }).toString();
  const r = await raw('/get-file-info?' + qs, token, { timeout: 12000 });
  const d = r && r.downloadInfo;
  if (!d || !(d.urls || d.url)) throw new Error('нет ссылки');
  const codec = String(d.codec || '').toLowerCase();
  const url = ys.add({ urls: d.urls || [d.url], key: d.key, codec });
  return { url, preview: false, bitrate: d.bitrate || 0, codec, quality: d.quality || q, lossless: /flac/.test(codec) };
}
const tracks = (l) => (l || []).map(track).filter(Boolean);
const artist = (a) => (a ? { id: String(a.id), name: a.name, photo: cover((a.cover && a.cover.uri) || a.ogImage), genres: a.genres || [] } : null);
// плейлист Яндекса (подборки редакции, «Плейлист дня», «Дежавю»…) → простой вид
const playlist = (p) => (p && (p.kind != null) ? {
  uid: String((p.owner && p.owner.uid) || p.uid || ''), kind: String(p.kind), title: p.title || 'Плейлист', made: String(p.created || '').slice(0, 10), by: String((p.owner && (p.owner.name || p.owner.login)) || ''), ya: !!(p.owner && (p.owner.verified || /^(yamusic|yandex)/i.test(p.owner.login || ''))), upd: String(p.modified || '').slice(0, 10),
  desc: String(p.description || '').replace(/\s+/g, ' ').slice(0, 220), count: p.trackCount || 0,
  cover: cover((p.cover && (p.cover.uri || (p.cover.itemsUri && p.cover.itemsUri[0]))) || p.ogImage),
  coverBig: cover((p.cover && (p.cover.uri || (p.cover.itemsUri && p.cover.itemsUri[0]))) || p.ogImage, '1000x1000'),
} : null);
const album = (a) => (a ? {
  id: String(a.id), title: a.title, artist: (a.artists || []).map((x) => x.name).join(', '),
  artistId: a.artists && a.artists[0] ? String(a.artists[0].id) : '', cover: cover(a.coverUri), coverBig: cover(a.coverUri, '1000x1000'),
  year: a.year || null, type: a.type || 'album', count: a.trackCount || 0, date: String(a.releaseDate || '').slice(0, 10),
} : null);

// номер аккаунта (нужен для «Мне нравится»); запоминаем на время работы программы
const uids = new Map();
async function myUid(token) {
  if (uids.has(token)) return uids.get(token);
  const r = await raw('/account/status', token);
  const uid = String((r && r.account && r.account.uid) || '');
  if (!uid) throw new Error('Яндекс не отдал номер аккаунта');
  uids.set(token, uid); return uid;
}

// ---------- точки API ----------
const api = {
  async account(token) {
    token = clean(token);
    if (!token) return { auth: false };
    try {
      const r = await raw('/account/status', token);
      const uid = String((r && r.account && r.account.uid) || '');
      // без номера аккаунта Яндекс токен не признал (так отвечает на чужой/испорченный токен)
      if (!uid) { tokenBad = 'Токен не подошёл'; return { auth: false, kind: 'bad', error: 'Яндекс не принял токен — возможно, он устарел. Получите новый' }; }
      tokenBad = ''; uids.set(token, uid);
      hasPlus = !!(r.plus && r.plus.hasPlus);
      return { auth: true, uid, login: (r.account && (r.account.displayName || r.account.login)) || '', plus: hasPlus };
    } catch (e) {
      // три разные причины — у каждой своё сообщение: токен не подошёл / нет интернета / Яндекс не отвечает
      const st = e && e.status; const net = !st && /fetch failed|ENOTFOUND|EAI_AGAIN|ECONNREFUSED|ECONNRESET|ENETUNREACH|network/i.test(String((e && (e.message + ' ' + (e.cause && e.cause.code))) || ''));
      const kind = st === 401 || st === 403 ? 'bad' : net ? 'net' : 'down';
      tokenBad = kind === 'bad' ? 'Токен не подошёл: ' + e.message : '';
      const error = kind === 'bad' ? 'Яндекс не принял токен — возможно, он устарел. Получите новый' : kind === 'net' ? 'Нет интернета — проверьте подключение' : 'Яндекс сейчас не отвечает — попробуйте чуть позже';
      return { auth: false, kind, error };
    }
  },
  async search(token, q) {
    const r = await ym('/search?text=' + encodeURIComponent(q) + '&type=all&page=0&nocorrect=false', token);
    return {
      tracks: tracks(r && r.tracks && r.tracks.results).slice(0, 30),
      artists: ((r && r.artists && r.artists.results) || []).map(artist).filter(Boolean).slice(0, 12),
      albums: ((r && r.albums && r.albums.results) || []).map(album).filter(Boolean).slice(0, 12),
      playlists: ((r && r.playlists && r.playlists.results) || []).map(playlist).filter(Boolean).slice(0, 12),
      // «лучший результат» Яндекса: исполнитель, трек, альбом или плейлист
      best: (() => { const b = r && r.best; const f = b && { artist, album, track, playlist }[b.type]; const v = f && b.result ? f(b.result) : null; return v ? { type: b.type, v } : null; })(),
    };
  },
  async chart(token) {
    const r = await ym('/landing3/chart/russia', token);
    return tracks(((r && r.chart && r.chart.tracks) || []).map((x) => x.track)).slice(0, 100);
  },
  async artist(token, id) {
    const [bi, tr] = await Promise.all([
      ym('/artists/' + id + '/brief-info', token),
      ym('/artists/' + id + '/tracks?page-size=50', token).catch(() => null),
    ]);
    const al = await ym('/artists/' + id + '/direct-albums?page-size=50&sort-by=year', token).catch(() => null);
    const a0 = bi && bi.artist; const info = artist(a0);
    if (info) {
      const d = a0.description;
      info.description = (d && (d.text || d)) || '';
      if (typeof info.description !== 'string') info.description = '';
      info.counts = a0.counts || {}; info.video = vlink(bi.backgroundVideoUrl || a0.backgroundVideoUrl || (a0.cover && a0.cover.videoUrl));
      info.countries = a0.countries || [];
      // настоящая статистика Яндекс Музыки (brief-info): слушатели за месяц и их прирост, лайки исполнителя,
      // число треков и альбомов во всём каталоге (а не только загруженных 50)
      const st = bi.stats || {};
      info.listeners = st.lastMonthListeners || 0;
      info.listenersDelta = st.lastMonthListenersDelta || 0;
      info.likes = a0.likesCount || 0;
      info.ratingMonth = (a0.ratings && a0.ratings.month) || 0;
      info.photoBig = cover((a0.cover && a0.cover.uri) || a0.ogImage, '1000x1000');
      const all = (al && al.albums) || [];   // год первого релиза — только если список альбомов полный
      const years = all.length < 50 ? all.map((x) => x.year).filter((y) => y > 1900) : [];
      info.firstYear = years.length ? Math.min(...years) : 0;
    }
    return {
      info,
      tracks: tracks((tr && tr.tracks) || (bi && bi.popularTracks)),
      albums: ((al && al.albums) || (bi && bi.albums) || []).map(album).filter(Boolean),
      similar: ((bi && bi.similarArtists) || []).map(artist).filter(Boolean).slice(0, 12),
    };
  },
  // витрина главной: персональные подборки (нужен вход), новые релизы, подборки редакции
  async landing(token) {
    const r = await ym('/landing3?blocks=personalplaylists,new-releases,new-playlists', token, { timeout: 12000 });
    const out = { personal: [], releases: [], playlists: [] }; const seen = new Set();
    for (const b of (r && r.blocks) || []) for (const e of b.entities || []) {
      const d = e && e.data;
      if (e.type === 'personal-playlist' && d && d.data) { const p = playlist(d.data); if (p && p.uid) out.personal.push({ ...p, special: d.type || '' }); }
      else if (e.type === 'album' && d) { const a = album(d); if (a && !seen.has('a' + a.id)) { seen.add('a' + a.id); out.releases.push(a); } }
      else if (e.type === 'playlist' && d) { const p = playlist(d); if (p && p.uid && !seen.has('p' + p.uid + p.kind)) { seen.add('p' + p.uid + p.kind); out.playlists.push(p); } }
    }
    return out;
  },
  // треки плейлиста Яндекса; если пришли только номера треков — дозапрашиваем сами треки
  async playlist(token, uid, kind) {
    const p = await ym('/users/' + encodeURIComponent(uid) + '/playlists/' + encodeURIComponent(kind), token);
    const short = (p && p.tracks) || [];
    let full = short.map((x) => x && x.track).filter(Boolean);
    if (!full.length && short.length) {
      const ids = short.slice(0, 150).map((x) => x.id + (x.albumId ? ':' + x.albumId : '')).join(',');
      full = (await ym('/tracks', token, { method: 'POST', form: { 'track-ids': ids, 'with-positions': 'false' } }).catch(() => [])) || [];
    }
    return { info: playlist(p), tracks: tracks(full) };
  },
  async artistInfo(token, id) {
    const bi = await ym('/artists/' + id + '/brief-info', token);
    return artist(bi && bi.artist);
  },
  async album(token, id) {
    const a = await ym('/albums/' + id + '/with-tracks', token);
    return { info: album(a), tracks: tracks([].concat(...((a && a.volumes) || []))) };
  },
  // «Моя волна» — персональный бесконечный поток Яндекса (нужен вход)
  // «Моя волна». cfg — фильтры «Моего пульса»: mood (fun / active / calm / sad / all), kind (favorite / discover /
  // popular / default), lang (russian / not-russian / any). Это настройки самой волны Яндекса (как «Настроить» в
  // приложении Яндекс Музыки) — отправляются, только когда меняются. after — id последнего трека в очереди:
  // Яндекс продолжает поток с этого места.
  async wave(token, after, cfg) {
    if (!clean(token)) return { tracks: [], need: 'token' };
    const c = { mood: 'all', kind: 'default', lang: 'any', ...(cfg || {}) };
    const k = [clean(token).slice(-6), c.mood, c.kind, c.lang].join('|');
    if (cfg && k !== waveCfgKey) {   // фильтры не трогали — настройки волны в аккаунте не меняем
      try { await raw('/rotor/station/user:onyourwave/settings3', clean(token), { method: 'POST', json: { moodEnergy: c.mood, diversity: c.kind, language: c.lang, type: 'rotor' }, timeout: 8000 }); waveCfgKey = k; waveStarted = false; }
      catch (e) { console.log('[ym] wave settings →', e && e.message); }
    }
    if (!waveStarted) { waveStarted = true; this.waveFeedback(token, 'radioStarted', '', 0).catch(() => {}); }
    const r = await ym('/rotor/station/user:onyourwave/tracks?settings2=true' + (after ? '&queue=' + encodeURIComponent(after) : ''), token, { timeout: 10000 });
    if (r && r.batchId) waveBatch = r.batchId;
    return { tracks: tracks(((r && r.sequence) || []).map((x) => x.track)) };
  },
  // отзыв волне: трек начали / пролистнули / дослушали — без этого Яндекс иногда отдаёт одну и ту же пачку снова
  async waveFeedback(token, type, trackId, played) {
    if (!clean(token)) return false;
    const body = { type, timestamp: new Date().toISOString(), from: 'desktop_win-radio-user-onyourwave' };
    if (trackId) { body.trackId = String(trackId); body.totalPlayedSeconds = Math.max(0, Math.round(played || 0)); }
    await raw('/rotor/station/user:onyourwave/feedback' + (waveBatch ? '?batch-id=' + encodeURIComponent(waveBatch) : ''), clean(token), { method: 'POST', json: body, timeout: 8000 });
    return true;
  },
  // звук трека. q — качество: 'lq' (низкое, AAC 64), 'nq' (среднее, AAC 192), 'lossless' (без потерь, FLAC до 24/48).
  // С Плюсом — новый способ Яндекса (get-file-info): там есть FLAC, приходит зашифрованным, расшифровывает yastream.js.
  // Без входа или без Плюса, или если новый способ не ответил — прежний (MP3 до 320, без входа — 30-секундный фрагмент).
  // preview = true — Яндекс отдал только фрагмент.
  async stream(token, id, q) {
    token = clean(token); q = ['lq', 'nq', 'lossless'].includes(q) ? q : 'lossless';
    if (token && hasPlus !== false) {
      try { return await fileInfo(token, id, q); }
      catch (e) { console.log('[ym] get-file-info', id, '→', e && e.message); }
    }
    const infos = await ym('/tracks/' + id + '/download-info', token);
    const ok = (infos || []).filter((i) => ['mp3', 'aac', 'he-aac'].includes(String(i.codec).toLowerCase()) && i.downloadInfoUrl);
    if (!ok.length) throw new Error('Яндекс не отдал звук для этого трека');
    const cap = q === 'lq' ? 128 : q === 'nq' ? 192 : 999;
    ok.sort((a, b) => ((b.codec === 'mp3') - (a.codec === 'mp3')) || (((b.bitrateInKbps || 0) <= cap) - ((a.bitrateInKbps || 0) <= cap)) || ((b.bitrateInKbps || 0) - (a.bitrateInKbps || 0)));
    const best = ok[0];
    const xml = await raw(best.downloadInfoUrl, token, { text: true });
    const tag = (n) => ((xml.match(new RegExp('<' + n + '>([^<]*)</' + n + '>')) || [])[1] || '');
    const host = tag('host'), path = tag('path'), ts = tag('ts'), s = tag('s');
    if (!host || !path) throw new Error('Не удалось получить ссылку на звук');
    const sign = crypto.createHash('md5').update(SIGN_SALT + path.slice(1) + s).digest('hex');
    const url = ys.add({ urls: ['https://' + host + '/get-mp3/' + sign + '/' + ts + path], codec: best.codec });
    return { url, preview: !!best.preview, bitrate: best.bitrateInKbps, codec: best.codec, quality: q === 'lossless' ? 'hq' : q, lossless: false };
  },
  // текст песни. Порядок: живой текст Яндекса (LRC) → живой из открытой базы LRCLIB → обычный текст Яндекса → обычный из LRCLIB.
  // meta — { title, artist, album, dur } для поиска в LRCLIB. → { synced, lines: [{ t, text }], writers, source } или { none, why }
  async lyrics(token, id, meta = {}) {
    id = String(id).split(':')[0]; token = clean(token);
    const why = [];
    const ya = async (format) => {
      if (!token) throw new Error('нужен вход');
      const ts = Math.floor(Date.now() / 1000);
      const sign = crypto.createHmac('sha256', LYR_KEY).update(id + ts).digest('base64');
      // напрямую, без «запасного» режима: отказ здесь не значит, что токен плохой
      const r = await raw('/tracks/' + id + '/lyrics?format=' + format + '&timeStamp=' + ts + '&sign=' + encodeURIComponent(sign), token);
      if (!r || !r.downloadUrl) throw new Error('нет текста');
      const text = await raw(r.downloadUrl, '', { text: true });
      return { text, writers: (r.writers || []).join(', ') };
    };
    const [yLrc, lib] = await Promise.all([
      ya('LRC').catch((e) => { why.push('Яндекс (живой): ' + errText(e)); return null; }),
      lrclib(meta).catch((e) => { why.push('LRCLIB: ' + errText(e)); return null; }),
    ]);
    const y = yLrc && parseLrc(yLrc.text);
    const l = lib && lib.syncedLyrics && parseLrc(lib.syncedLyrics);
    const hasW = (x) => !!(x && x.some((ln) => ln.w));
    // время по словам важнее: если оно есть только в LRCLIB — берём LRCLIB
    if (hasW(l) && !hasW(y)) return { synced: true, words: true, lines: l, writers: (yLrc && yLrc.writers) || '', source: 'LRCLIB (по словам)' };
    if (y) return { synced: true, words: hasW(y), lines: y, writers: yLrc.writers, source: 'Яндекс Музыка' };
    if (l) return { synced: true, words: hasW(l), lines: l, writers: '', source: 'LRCLIB' };
    if (lib && lib.instrumental) return { none: true, instrumental: true, why: [] };
    const yTxt = await ya('TEXT').catch((e) => { why.push('Яндекс (текст): ' + errText(e)); return null; });
    const plain = (yTxt && yTxt.text.trim() && yTxt) || (lib && lib.plainLyrics && { text: lib.plainLyrics, writers: '' });
    if (plain) return { synced: false, lines: plain.text.split(/\r?\n/).map((text) => ({ t: -1, text: text.trim() })), writers: plain.writers, source: plain === yTxt ? 'Яндекс Музыка' : 'LRCLIB' };
    console.log('[lyrics]', id, why.join(' | '));
    return { none: true, why };
  },
  // ---------- «Мне нравится» в Яндекс Музыке — общее «Любимое» для компьютера и телефона ----------
  // Только с токеном и без запасного «без входа»: эти данные принадлежат аккаунту.
  async likes(token) {
    token = clean(token); if (!token) throw new Error('Нужен вход в Яндекс Музыку');
    const uid = await myUid(token);
    const r = await raw('/users/' + uid + '/likes/tracks', token, { timeout: 20000 });
    const l = (r && r.library && r.library.tracks) || [];
    return { uid, ids: l.map((x) => ({ id: String(x.id).split(':')[0], album: x.albumId ? String(x.albumId) : '', ts: x.timestamp || '' })).filter((x) => /^\d+$/.test(x.id)) };
  },
  // треки по номерам (для лайков, поставленных на другом устройстве), по 100 за запрос
  async tracksById(token, ids) {
    token = clean(token); const out = [];
    for (let i = 0; i < ids.length; i += 100) {
      const part = ids.slice(i, i + 100).join(',');
      const r = await raw('/tracks', token, { method: 'POST', form: { 'track-ids': part, 'with-positions': 'false' }, timeout: 20000 });
      out.push(...tracks(r || []));
    }
    return out;
  },
  // поставить или снять лайк сразу у нескольких треков (ids — «номер:альбом» или «номер»)
  async likeSet(token, ids, on) {
    token = clean(token); if (!token || !ids.length) return true;
    const uid = await myUid(token);
    for (let i = 0; i < ids.length; i += 100) {
      await raw('/users/' + uid + '/likes/tracks/' + (on ? 'add-multiple' : 'remove'), token, { method: 'POST', form: { 'track-ids': ids.slice(i, i + 100).join(',') } });
    }
    return true;
  },
  tokenProblem() { return tokenBad; },
};

// ---------- живые тексты: разбор LRC и открытая база LRCLIB (lrclib.net — без ключей и регистрации) ----------
const errText = (e) => (e && e.status ? 'ответ ' + e.status : '') + (e && e.message && !/^HTTP \d+$/.test(e.message) ? (e.status ? ', ' : '') + e.message : '');
// LRC: «[мм:сс.хх] строка». Расширенный LRC (Enhanced LRC) ещё и со временем каждого слова:
// «[00:12.00] <00:12.10> Что <00:12.40> ты <00:12.62> где-то <00:13.30>» → у строки w: [{ t, s, l }] —
// начало слова (секунды), с какой буквы строки оно начинается и сколько в нём букв; e — когда строка допета.
const ts2s = (m, s) => +m * 60 + parseFloat(String(s).replace(':', '.'));
function parseLrc(text) {
  if (!text || !/\[\d+:\d+/.test(text)) return null;
  const lines = [];
  for (const ln of String(text).split(/\r?\n/)) {
    const tags = [...ln.matchAll(/\[(\d+):(\d+(?:[.:]\d+)?)\]/g)]; if (!tags.length) continue;
    const body = ln.replace(/\[[^\]]*\]/g, '');
    let w = null, e = 0, plain = body;
    if (/<\d+:\d+(?:[.:]\d+)?>/.test(body)) {
      w = []; plain = '';
      const parts = body.split(/(<\d+:\d+(?:[.:]\d+)?>)/);
      let at = null;
      for (const part of parts) {
        const m = part.match(/^<(\d+):(\d+(?:[.:]\d+)?)>$/);
        if (m) { at = ts2s(m[1], m[2]); e = at; continue; }
        const word = part.replace(/\s+/g, ' ').trim(); if (!word) continue;
        if (plain) plain += ' ';
        if (at != null) w.push({ t: at, s: plain.length, l: word.length });
        plain += word;
      }
      if (!w.length) w = null;
    }
    const t = plain.trim();
    for (const m of tags) lines.push(w ? { t: ts2s(m[1], m[2]), text: t, w, e } : { t: ts2s(m[1], m[2]), text: t });
  }
  lines.sort((a, b) => a.t - b.t);
  return lines.length ? lines : null;
}
const LRCLIB_UA = 'Pulse Desktop (alpha; Windows music player)';
const bare = (s) => String(s || '').replace(/\s*[([].*?[)\]]\s*/g, ' ').replace(/\s+/g, ' ').trim();
async function lrclib({ title, artist, album, dur } = {}) {
  if (!title || !artist) throw new Error('нет названия');
  const get = async (q) => {
    const r = await fetch('https://lrclib.net/api/search?' + new URLSearchParams(q), { headers: { 'User-Agent': LRCLIB_UA }, signal: AbortSignal.timeout(10000) });
    if (!r.ok) throw Object.assign(new Error('HTTP ' + r.status), { status: r.status });
    return r.json();
  };
  let list = await get({ track_name: title, artist_name: artist });
  if (!list.length && bare(title) !== title) list = await get({ track_name: bare(title), artist_name: artist });
  if (!list.length) list = await get({ q: bare(title) + ' ' + artist });
  if (!list.length) throw new Error('не нашлось');
  // ближе всего по длительности; среди близких — с живым текстом
  const d = (x) => (dur ? Math.abs((x.duration || 0) - dur) : 0);
  const ok = list.filter((x) => !dur || d(x) <= 4);
  const pool = ok.length ? ok : list;
  pool.sort((a, b) => (!!b.syncedLyrics - !!a.syncedLyrics) || (d(a) - d(b)));
  return pool[0];
}

return api;

})();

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
