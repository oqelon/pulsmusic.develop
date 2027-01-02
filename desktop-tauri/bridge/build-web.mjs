// Собирает pulse-bridge.js для веб-версии (pulsmusic.ru/web): node-shims.js + yandex.js (выпущенный) + web-bridge.js.
// Замены в yandex.js — те же места, что в build.mjs (программа), только запросы идут через сервер Пульса,
// а ссылки на звук — прямые (см. web-bridge.js).
//   node build-web.mjs <путь к yandex.js> <файл результата>
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const [, , yaPath, outFile] = process.argv;
const here = path.dirname(fileURLToPath(import.meta.url));
let y = fs.readFileSync(yaPath, 'utf8');
function swap(from, to, count) {
  const n = y.split(from).length - 1;
  if (n !== count) throw new Error(`ожидалось ${count} × «${from}», найдено ${n} — yandex.js изменился, проверьте замены`);
  y = y.split(from).join(to);
}
swap("const crypto = require('crypto');", 'const crypto = PulseShims.crypto;', 1);
swap("const ys = require('./yastream');", 'const ys = { add: (o) => window.__PULSE_WEB__.yaAdd(o) };', 1);
swap('module.exports = api;', 'return api;', 1);
// 22.12 полная дата выхода альбома и даты плейлиста: Яндекс их присылает, а yandex.js брал только год
swap("type: a.type || 'album', count: a.trackCount || 0,", "type: a.type || 'album', count: a.trackCount || 0, date: String(a.releaseDate || '').slice(0, 10),", 1);
swap("title: p.title || 'Плейлист',", "title: p.title || 'Плейлист', made: String(p.created || '').slice(0, 10), by: String((p.owner && (p.owner.name || p.owner.login)) || ''), ya: !!(p.owner && (p.owner.verified || /^(yamusic|yandex)/i.test(p.owner.login || ''))), upd: String(p.modified || '').slice(0, 10),", 1);
// 25.12 в списке ответа попалось пустое место (null) — раньше из-за одного такого не открывалась вся страница: выбрасываем при чтении
swap('return d ? d.result : null;', 'return d ? tidy(d.result) : null;', 1);
swap('async function raw(path,', 'const tidy = (v) => { if (!v || typeof v !== "object") return v; if (Array.isArray(v)) return v.filter((x) => x != null).map(tidy); for (const k in v) v[k] = tidy(v[k]); return v; };\nasync function raw(path,', 1);
// 02.01 видео на странице исполнителя (есть не у всех): Яндекс присылает ссылку рядом со сведениями об исполнителе
swap("info.counts = a0.counts || {};", "info.counts = a0.counts || {}; info.video = vlink(bi.backgroundVideoUrl || a0.backgroundVideoUrl || (a0.cover && a0.cover.videoUrl));", 1);
swap('async function raw(path,', "const vlink = (u) => { u = String(u || '').trim(); if (!u) return ''; if (u.startsWith('//')) u = 'https:' + u; else if (!/^[a-z]+:/i.test(u)) u = 'https://' + u; return u.replace(/^http:/i, 'https:').replace(/^(?!https:).*$/i, ''); };\nasync function raw(path,", 1);
if (/require\(/.test(y)) throw new Error('в yandex.js остался require()');
const out = [fs.readFileSync(path.join(here, 'node-shims.js'), 'utf8'),
  `// ---- yandex.js (выпущенный файл, Node-части заменены — см. build-web.mjs) ----\nvar PulseYandex = (function () {\nconst fetch = (u, o) => window.__PULSE_WEB__.fetch(u, o);\n${y}\n})();\n`,
  fs.readFileSync(path.join(here, 'web-bridge.js'), 'utf8')].join('\n');
fs.writeFileSync(outFile, out);
console.log('pulse-bridge.js (веб):', out.length, 'байт');
