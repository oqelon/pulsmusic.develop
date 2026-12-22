// «Пульс Studio» в НАСТОЯЩЕЙ программе на Windows (WebView2, порт отладки 9222): своя музыка с обложками.
//   node qa-studio-win.mjs <папка с альбомом> <отдельный файл>
// Итог — строки STUDIO ok/НЕТ; хотя бы одно «НЕТ» — код выхода 1. Снимки — строками SHOT.
import { chromium } from 'playwright-core';
const [, , DIR, FILE] = process.argv; const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let br = null; for (let i = 0; i < 40 && !br; i++) { try { br = await chromium.connectOverCDP('http://127.0.0.1:9222'); } catch { await sleep(1500); } }
if (!br) { console.log('STUDIO НЕТ подключения к WebView2'); process.exit(1); }
const page = br.contexts()[0].pages().find((p) => !/devtools/.test(p.url())); let bad = 0;
const ok = (n, c, x) => { if (!c) bad++; console.log('STUDIO ' + (c ? 'ok ' : 'НЕТ ') + n + (x ? ' — ' + x : '')); };
const errs = []; page.on('console', (m) => { if (m.type() === 'error') errs.push(m.text().slice(0, 240)); }); page.on('pageerror', (e) => errs.push('JS ' + e.message.slice(0, 240)));
const shot = async (n) => { try { const e = (await page.screenshot({ type: 'jpeg', quality: 60 })).toString('base64'); for (let i = 0; i < e.length; i += 4000) console.log('SHOT', n, e.slice(i, i + 4000)); } catch {} };
const press = async (re, scope = 'body') => { const r = await page.evaluate(([src, scope]) => { const x = new RegExp(src); const e = [...document.querySelectorAll(scope + ' button, ' + scope + ' [role=button]')].find((b) => b.getClientRects().length && x.test((b.getAttribute('aria-label') || b.innerText || '').trim())); if (e) e.click(); return !!e; }, [re.source, scope]); await sleep(1100); return r; };
await sleep(4000); console.log('STUDIO адрес окна', page.url());
await press(/Продолжить без входа/); for (let i = 0; i < 8; i++) if (!(await press(/^(Пропустить|Дальше|Готово|Начать слушать)/))) break;
const inv = (c, a) => page.evaluate(([c, a]) => window.__TAURI__.core.invoke(c, a), [c, a]);
ok('добавлены папка и файл', (await inv('local_add', { paths: [DIR, FILE] })) === 2);
let L = null; for (let i = 0; i < 40; i++) { L = await inv('local_list'); if (L.tracks.length >= 2 && !L.scanning) break; await sleep(500); }
ok('треки разобраны', L.tracks.length >= 2, String(L.tracks.length)); ok('у каждого трека есть обложка', L.tracks.every((t) => t.cover), JSON.stringify(L.tracks.map((t) => [t.title, t.cover, t.coverBig])));
ok('большая обложка уменьшена для списка', L.tracks.some((t) => t.cover && t.coverBig && t.cover !== t.coverBig));
ok('открылась Studio', (await press(/^(Открыть «Пульс Studio»|Пульс Studio)$/)) && (await page.evaluate(() => !!document.querySelector('.studio'))));
await press(/^Медиатека$/, '.sn-t'); await sleep(1500);
const imgs = (s) => page.evaluate((s) => [...document.querySelectorAll(s)].map((i) => i.naturalWidth + ' ' + i.currentSrc), s);
let im = await imgs('.lm-cv img'); ok('обложки в медиатеке', im.length >= 2 && im.every((x) => !x.startsWith('0 ')), im.join(', ')); await shot('медиатека');
ok('кнопки добавления в медиатеке', await page.evaluate(() => /Добавить файлы/.test((document.querySelector('.lm-add') || {}).innerText || '') && /Добавить папку/.test(document.querySelector('.lm-add').innerText)));
await page.evaluate(() => document.querySelector('.lm-play').click()); await sleep(2500); await press(/^Проигрыватели$/, '.sn-t'); await sleep(1200);
im = await imgs('.rt-box .rt-pic img'); ok('обложка на пластинке', im.length > 0 && im.every((x) => !x.startsWith('0 ')), im.join(', '));
for (let i = 0; i < 24 && !(im = await imgs('.topbar .isl img')).some((x) => !x.startsWith('0 ')); i++) await sleep(1000); /* остров сперва может показывать подсказку клавиш */ ok('обложка в острове', im.length > 0 && im.every((x) => !x.startsWith('0 ')), im.join(', ')); await shot('проигрыватель');
await press(/^Запись$/, '.sn-t'); await sleep(1200); ok('значки окна тёмные на светлом', await page.evaluate(() => document.documentElement.classList.contains('st-light'))); ok('окно записи', await page.evaluate(() => !!document.querySelector('.rc'))); await shot('запись');
const csp = errs.filter((e) => /pulsefile|Content Security/.test(e)); ok('окно не запрещает свои обложки', !csp.length, csp.slice(0, 2).join(' | '));
console.log('STUDIO прочие ошибки', JSON.stringify(errs.slice(0, 8)));
await br.close().catch(() => {}); process.exit(bad ? 1 : 0);
