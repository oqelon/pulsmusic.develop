// Сборка веб-версии Пульса (pulsmusic.ru/web) — та же сборка интерфейса, что у программы (app-dist.zip),
// плюс веб-мост (bridge/web-bridge.js), страница, manifest, Service Worker и значки из web/.
//   node tools/build-web.mjs <папка результата> [версия yandex.js, по умолчанию 0.38.0]
// Перед этим: node tools/build-ui.mjs <папка pulse-desktop> (обновляет app-dist.zip).
import { readFileSync, writeFileSync, mkdirSync, rmSync, cpSync, readdirSync, existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, '..');
const out = path.resolve(process.argv[2] || path.join(root, 'web-dist'));
const yver = process.argv[3] || '0.38.0';
const tmp = path.join(os.tmpdir(), 'pulse-web-' + process.pid);
rmSync(tmp, { recursive: true, force: true }); mkdirSync(tmp, { recursive: true });
execFileSync('unzip', ['-q', path.join(root, 'app-dist.zip'), 'dist/*', '-d', tmp]);
const yzip = path.join(root, '..', 'updates', yver, 'pulse-app-' + yver + '.zip');
if (!existsSync(yzip)) throw new Error('нет ' + yzip);
execFileSync('unzip', ['-q', yzip, 'yandex.js', '-d', tmp]);
execFileSync('node', [path.join(root, 'bridge', 'build-web.mjs'), path.join(tmp, 'yandex.js'), path.join(tmp, 'pulse-bridge.js')], { stdio: 'inherit' });

const ver = readFileSync(path.join(root, 'RELEASE'), 'utf8').trim();
const files = { 'app.js': readFileSync(path.join(tmp, 'dist/app.js')), 'app.css': readFileSync(path.join(tmp, 'dist/app.css')), 'pulse-bridge.js': readFileSync(path.join(tmp, 'pulse-bridge.js')), 'boot.js': readFileSync(path.join(root, 'web/boot.js')) };
files['pulse-bridge.js'] = Buffer.concat([Buffer.from('window.__PULSE_WEB_VER__ = ' + JSON.stringify(ver) + ';\n'), files['pulse-bridge.js']]);
const h = createHash('sha256'); for (const k of Object.keys(files).sort()) h.update(k).update(files[k]);
h.update(readFileSync(path.join(root, 'web/index.html'))).update(readFileSync(path.join(root, 'web/sw.js')));
const H = h.digest('hex').slice(0, 12);

rmSync(out, { recursive: true, force: true }); mkdirSync(path.join(out, 'icons'), { recursive: true });
for (const [k, v] of Object.entries(files)) writeFileSync(path.join(out, k), v);
writeFileSync(path.join(out, 'ach3d.js'), readFileSync(path.join(tmp, 'dist/ach3d.js')));
if (existsSync(path.join(tmp, 'dist/fonts-OFL.txt'))) cpSync(path.join(tmp, 'dist/fonts-OFL.txt'), path.join(out, 'fonts-OFL.txt'));   // 20.12 лицензия шрифта Medeo
if (existsSync(path.join(tmp, 'dist/dj'))) cpSync(path.join(tmp, 'dist/dj'), path.join(out, 'dj'), { recursive: true });   // 14.12 голос DJ Пульса
if (existsSync(path.join(tmp, 'dist/launch'))) cpSync(path.join(tmp, 'dist/launch'), path.join(out, 'launch'), { recursive: true });   // 01.01.2027 заставка
if (existsSync(path.join(tmp, 'dist/ach'))) cpSync(path.join(tmp, 'dist/ach'), path.join(out, 'ach'), { recursive: true });   // 30.12 значки достижений
writeFileSync(path.join(out, 'index.html'), readFileSync(path.join(root, 'web/index.html'), 'utf8').split('__H__').join(H));
writeFileSync(path.join(out, 'sw.js'), readFileSync(path.join(root, 'web/sw.js'), 'utf8').split('__H__').join(H));
cpSync(path.join(root, 'web/manifest.webmanifest'), path.join(out, 'manifest.webmanifest'));
for (const f of readdirSync(path.join(root, 'web/icons'))) cpSync(path.join(root, 'web/icons', f), path.join(out, 'icons', f));
writeFileSync(path.join(out, 'version.json'), JSON.stringify({ version: ver, build: H, date: new Date().toISOString().slice(0, 10) }) + '\n');
rmSync(tmp, { recursive: true, force: true });
console.log('веб-версия', ver, 'сборка', H, '→', out);
