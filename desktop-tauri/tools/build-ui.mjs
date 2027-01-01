// Сборка интерфейса Пульса для Tauri → desktop-tauri/app-dist.zip (dist/: app.js, index.html, ach3d.js, dj/*.mp3).
// Те же настройки, что в build-ui.mjs Electron-версии, но в отдельную папку: dist Electron-версии не трогается.
//   node tools/build-ui.mjs <папка pulse-desktop>
// esbuild: из NODE_PATH (или node_modules рядом).
import { readFileSync, writeFileSync, mkdirSync, copyFileSync, rmSync, existsSync, cpSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath } from 'node:url';
import { splitCss } from './css-split.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const src = path.resolve(process.argv[2] || '../pulse-desktop');
const require = createRequire(path.join(process.env.ESBUILD_DIR || src, 'x.js'));   // ESBUILD_DIR — папка с node_modules (esbuild, react, react-dom)
const { build, transform } = require('esbuild');
const out = path.join(os.tmpdir(), 'pulse-tauri-ui-' + process.pid);
rmSync(out, { recursive: true, force: true });
mkdirSync(path.join(out, 'dist'), { recursive: true });
// 31.12 веб: Пульс Studio там нет (решение владельца), поэтому её страницы со всем содержимым — проигрыватели, полка, журналы, запись — в сборку не идут
const noStudio = { name: 'no-studio', setup(b) {
  b.onResolve({ filter: /pages\/Studio(Phone)?$/ }, (a) => ({ path: a.path, namespace: 'no-studio' }));
  b.onLoad({ filter: /.*/, namespace: 'no-studio' }, () => ({ contents: 'const N = () => null; export { N as Studio, N as StudioTop, N as StudioDock, N as StudioPhone };', loader: 'js' }));
} };
await build({
  plugins: process.env.PULSE_WEB ? [noStudio] : [],
  entryPoints: [path.join(src, 'src/main.jsx')], bundle: true, minify: !process.env.PULSE_NOMIN, ...(process.env.PULSE_NOMIN ? { minifyWhitespace: true, minifySyntax: true } : {}), outfile: path.join(out, 'dist/app.js'), format: 'iife', target: ['chrome120', 'safari15'],   // safari15: Mac (WebKit) — esbuild добавит -webkit- (user-select, backdrop-filter…)
  jsx: 'automatic', loader: { '.js': 'jsx', '.png': 'dataurl', '.jpg': 'dataurl', '.woff': 'dataurl', '.woff2': 'dataurl' },
  // номер выпуска — из desktop-tauri/RELEASE (его же ставит сборка выпуска): шапка, профиль, экран входа
  define: { 'process.env.NODE_ENV': '"production"', __PULSE_VER__: JSON.stringify(readFileSync(path.join(here, '..', 'RELEASE'), 'utf8').trim()) }, logLevel: 'warning', absWorkingDir: src,
  nodePaths: process.env.ESBUILD_DIR ? [path.join(process.env.ESBUILD_DIR, 'node_modules')] : [],
});
// 30.12 списки :is(…) в конце селекторов — по отдельности: вид тот же, стили считаются в разы быстрее (css-split.mjs)
if (!process.env.PULSE_NOSPLIT) { const f = path.join(out, 'dist/app.css'); writeFileSync(f, splitCss(readFileSync(f, 'utf8')).css); }
copyFileSync(path.join(src, 'src/index.html'), path.join(out, 'dist/index.html'));
// 14.12 голос DJ Пульса: реплики WAV (как записаны, без обработки) — рядом с app.js (dist/dj/), интерфейс берёт их запросом по мере надобности
if (existsSync(path.join(src, 'src/assets/dj'))) cpSync(path.join(src, 'src/assets/dj'), path.join(out, 'dist/dj'), { recursive: true });
// 22.12 комната Пульс Studio: слои света (dist/room/)
if (existsSync(path.join(src, 'src/assets/room'))) cpSync(path.join(src, 'src/assets/room'), path.join(out, 'dist/room'), { recursive: true });
// 22.12 ретро-проигрыватели Пульс Studio: корпуса и детали (dist/retro/)
if (existsSync(path.join(src, 'src/assets/retro'))) cpSync(path.join(src, 'src/assets/retro'), path.join(out, 'dist/retro'), { recursive: true });
// 23.12 «Журналы» Studio: картинки номеров (dist/mag/)
if (existsSync(path.join(src, 'src/assets/mag'))) cpSync(path.join(src, 'src/assets/mag'), path.join(out, 'dist/mag'), { recursive: true });
if (existsSync(path.join(src, 'src/assets/shelf'))) cpSync(path.join(src, 'src/assets/shelf'), path.join(out, 'dist/shelf'), { recursive: true });   // «Полка»: фактура картона
if (existsSync(path.join(src, 'src/assets/stickers'))) cpSync(path.join(src, 'src/assets/stickers'), path.join(out, 'dist/stickers'), { recursive: true });   // 24.12 стикеры для альбомов
if (existsSync(path.join(src, 'src/assets/appicon'))) cpSync(path.join(src, 'src/assets/appicon'), path.join(out, 'dist/appicon'), { recursive: true });   // 23.12 плитки выбора значка
if (existsSync(path.join(src, 'src/assets/ach'))) cpSync(path.join(src, 'src/assets/ach'), path.join(out, 'dist/ach'), { recursive: true });   // 30.12 объёмные значки достижений
if (existsSync(path.join(src, 'src/assets/launch'))) cpSync(path.join(src, 'src/assets/launch'), path.join(out, 'dist/launch'), { recursive: true });   // 01.01.2027 заставка телефона: рисовальщик, данные знака, звук
// 20.12 шрифт Medeo Sans встроен в app.css; лицензия SIL OFL 1.1 едет рядом с ним
if (existsSync(path.join(src, 'src/assets/medeo-OFL.txt'))) copyFileSync(path.join(src, 'src/assets/medeo-OFL.txt'), path.join(out, 'dist/fonts-OFL.txt'));
const V = path.join(src, 'src/vendor/three-r128/');
const vendor = ['three.min.js', 'CopyShader.js', 'LuminosityHighPassShader.js', 'EffectComposer.js', 'ShaderPass.js', 'RenderPass.js', 'UnrealBloomPass.js', 'RoomEnvironment.js', 'RoundedBoxGeometry.js'].map((f) => readFileSync(V + f, 'utf8')).join('\n;\n');
const own = await transform(readFileSync(path.join(src, 'src/features/achievements/ach3d.js'), 'utf8'), { minify: true, target: ['chrome120', 'safari15'] });
writeFileSync(path.join(out, 'dist/ach3d.js'), '/* three.js r128 — MIT License, (c) 2010-2021 three.js authors */\n' + vendor + '\n;\n' + own.code);
// 23.12 полка Studio: 3D-альбом в руках (dist/shelf3d.js)
const s3 = await transform(readFileSync(path.join(src, 'src/features/shelf/gl3d.js'), 'utf8'), { minify: true, target: ['chrome120', 'safari15'] });
writeFileSync(path.join(out, 'dist/shelf3d.js'), '/* three.js r128 — MIT License, (c) 2010-2021 three.js authors */\n' + readFileSync(V + 'three.min.js', 'utf8') + '\n;\n' + s3.code);
const zip = path.join(here, '..', 'app-dist.zip');
rmSync(zip, { force: true });
execFileSync('zip', ['-qr', '-X', zip, 'dist'], { cwd: out });
console.log('готово:', zip);
