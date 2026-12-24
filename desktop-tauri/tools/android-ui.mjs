// Android-приложение Пульса: та же папка ui/, что у программы для компьютера, плюс:
//  • окно телефона: ширина экрана, без масштабирования пальцами, страница под строкой состояния и полоской жестов
//    (отступы присылает Android — мост, --a-sat…);
//  • связь окна с программой на Android идёт через http://ipc.localhost — разрешаем её правилам безопасности (CSP).
// Использование: node tools/android-ui.mjs ui
import fs from 'node:fs';
import path from 'node:path';
const dir = process.argv[2] || 'ui';
const p = path.join(dir, 'index.html');
let s = fs.readFileSync(p, 'utf8');
const vp = '<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover">';
if (!/name="viewport"/.test(s)) s = s.replace('<meta charset="utf-8">', '<meta charset="utf-8">\n' + vp + '\n<meta name="color-scheme" content="dark light">');
const add = ' http://ipc.localhost ipc: http://pulseya.localhost http://pulsefile.localhost';
const n0 = s;
s = s.replace(/(connect-src [^;"]*)/, (m) => m + add).replace(/(media-src [^;"]*)/, (m) => m + ' http://pulseya.localhost http://pulsefile.localhost').replace(/(img-src [^;"]*)/, (m) => m + ' http://pulsefile.localhost');
if (s === n0) { console.error('CSP не найден в index.html'); process.exit(1); }
fs.writeFileSync(p, s);
// 0.90.1 Пульс Studio есть и на телефоне: широкие картинки комнаты и заготовка для ПК ему не нужны
for (const d of ['room/room.webp', 'room/room-night.webp']) { const f = path.join(dir, d); if (fs.existsSync(f)) fs.rmSync(f); }
console.log('ui/ для Android: окно телефона и CSP готовы');
