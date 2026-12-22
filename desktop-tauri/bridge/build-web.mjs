// Собирает pulse-bridge.js для веб-версии (pulsmusic.ru/web): node-shims.js + yandex.js (выпущенный) + web-bridge.js.
// Замены в yandex.js — те же места, что в build.mjs (программа), только запросы идут через сервер «Пульса»,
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
swap("title: p.title || 'Плейлист',", "title: p.title || 'Плейлист', made: String(p.created || '').slice(0, 10), upd: String(p.modified || '').slice(0, 10),", 1);
if (/require\(/.test(y)) throw new Error('в yandex.js остался require()');
const out = [fs.readFileSync(path.join(here, 'node-shims.js'), 'utf8'),
  `// ---- yandex.js (выпущенный файл, Node-части заменены — см. build-web.mjs) ----\nvar PulseYandex = (function () {\nconst fetch = (u, o) => window.__PULSE_WEB__.fetch(u, o);\n${y}\n})();\n`,
  fs.readFileSync(path.join(here, 'web-bridge.js'), 'utf8')].join('\n');
fs.writeFileSync(outFile, out);
console.log('pulse-bridge.js (веб):', out.length, 'байт');
