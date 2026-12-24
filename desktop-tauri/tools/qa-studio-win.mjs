// Пульс Studio в НАСТОЯЩЕЙ программе на Windows (WebView2, порт отладки 9222): своя музыка с обложками.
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
// вход: одна кнопка → окно Яндекса внутри программы; закрыли, не войдя, — кнопка вернулась
{ const lab = () => page.evaluate(() => (document.querySelector('.w2-ya') || {}).innerText || ''); ok('экран входа без второго шага', await page.evaluate(() => !document.querySelector('.w2-step') && !!document.querySelector('.w2-ya')), JSON.stringify(await lab()));
  await page.click('.w2-ya'); await sleep(1500); console.log('STUDIO экран:', JSON.stringify(await page.evaluate(() => (document.querySelector('.w2-side') || {}).innerText || ''))); console.log('STUDIO ответ окна:', await page.evaluate(() => window.__TAURI__.core.invoke('ya_login').then(() => 'ок', (e) => 'сбой ' + e))); let w = null; for (let i = 0; i < 40 && !w; i++) { w = page.context().pages().find((x) => /yandex\.(ru|com)/.test(x.url())); await sleep(500); }
  ok('окно входа Яндекса открылось в программе', !!w, w ? w.url().replace(/\?.*/, '') : 'нет'); ok('кнопка ждёт вход', /Показать окно входа/.test(await lab()), JSON.stringify(await lab()));
  if (w) { await sleep(2500); await w.screenshot({ path: 'вход.png' }).catch(() => {}); console.log('STUDIO окно входа:', (await w.title().catch(() => '')).slice(0, 60)); await w.close().catch(() => {}); await sleep(1500); ok('окно закрыли — кнопка вернулась', /Войти через Яндекс/.test(await lab()), JSON.stringify(await lab())); } }
await press(/Продолжить без входа/); for (let i = 0; i < 8; i++) if (!(await press(/^(Пропустить|Дальше|Готово|Начать слушать)/))) break;
const inv = (c, a) => page.evaluate(([c, a]) => window.__TAURI__.core.invoke(c, a), [c, a]);
ok('добавлены папка и файл', (await inv('local_add', { paths: [DIR, FILE] })) === 2);
let L = null; for (let i = 0; i < 40; i++) { L = await inv('local_list'); if (L.tracks.length >= 2 && !L.scanning) break; await sleep(500); }
ok('треки разобраны', L.tracks.length >= 2, String(L.tracks.length)); ok('у каждого трека есть обложка', L.tracks.every((t) => t.cover), JSON.stringify(L.tracks.map((t) => [t.title, t.cover, t.coverBig])));
ok('большая обложка уменьшена для списка', L.tracks.some((t) => t.cover && t.coverBig && t.cover !== t.coverBig));
ok('открылась Studio', (await press(/^(Открыть Пульс Studio|Пульс Studio)$/)) && (await page.evaluate(() => !!document.querySelector('.studio'))));
await press(/^Медиатека$/, '.sn-t'); await sleep(1500);
const imgs = (s) => page.evaluate((s) => [...document.querySelectorAll(s)].map((i) => i.naturalWidth + ' ' + i.currentSrc), s);
let im = await imgs('.lm-cv img'); ok('обложки в медиатеке', im.length >= 2 && im.every((x) => !x.startsWith('0 ')), im.join(', ')); await shot('медиатека');
await page.evaluate(() => [...document.querySelectorAll('.studio button')].find((b) => /^Добавить/.test(b.getAttribute('aria-label') || b.dataset.tip || '')).click()); await sleep(500); ok('добавление в медиатеке', await page.evaluate(() => /файлы/i.test(document.body.innerText) && /папку/i.test(document.body.innerText))); await page.keyboard.press('Escape'); await sleep(400);
await page.evaluate(() => document.querySelector('.lm-play').click()); await sleep(2500); await press(/^Проигрыватели$/, '.sn-t'); await sleep(1200);
im = await imgs('.rt-box .rt-pic img'); ok('обложка на пластинке', im.length > 0 && im.every((x) => !x.startsWith('0 ')), im.join(', '));
for (let i = 0; i < 24 && !(im = await imgs('.topbar .isl img')).some((x) => !x.startsWith('0 ')); i++) await sleep(1000); /* остров сперва может показывать подсказку клавиш */ ok('обложка в острове', im.length > 0 && im.every((x) => !x.startsWith('0 ')), im.join(', ')); await shot('проигрыватель');
// своя обложка: через настоящую программу — поставить, увидеть, вернуть; потом с записью в папку
{ const pic = (c) => page.evaluate((c) => { const k = document.createElement('canvas'); k.width = k.height = 600; const g = k.getContext('2d'); g.fillStyle = c; g.fillRect(0, 0, 600, 600); return k.toDataURL('image/jpeg').split(',')[1]; }, c);
  const get = async () => (await inv('local_list')).tracks.find((t) => t.title === 'Первая'); const t0 = await get(); const call = (n, ...x) => page.evaluate(([n, x]) => window.pulse.local[n](...x).then((r) => 'ок ' + JSON.stringify(r), (e) => 'сбой ' + e), [n, x]);
  ok('замена обложек включена', await page.evaluate(() => window.pulse.local.canCover === true));
  const r1 = await call('coverSet', t0.id, 'f', await pic('#c03'), false), r2 = await call('coverSet', t0.id, 'b', await pic('#03c'), false); await sleep(700); const t1 = await get();
  const col = (u) => page.evaluate(async (u) => { const b = await createImageBitmap(await (await fetch(window.__TAURI__.core.convertFileSrc ? u.replace('pulsefile://', 'http://pulsefile.localhost/') : u)).blob()); const k = document.createElement('canvas'); k.width = k.height = 1; const g = k.getContext('2d'); g.drawImage(b, 0, 0, 1, 1); return [...g.getImageData(0, 0, 1, 1).data].slice(0, 3); }, u).catch((e) => String(e));
  ok('своя обложка спереди', t1.cover !== t0.cover && (await col(t1.coverBig || t1.cover))[0] > 150, r1 + ' ' + JSON.stringify([t1.cover, t1.coverBig, t1.own])); ok('своя обложка сзади', !!t1.coverBack && (await col(t1.coverBack))[2] > 150, r2 + ' ' + t1.coverBack);
  const r3 = await call('coverReset', t0.id, 'f'), r4 = await call('coverReset', t0.id, 'b'); await sleep(700); const t2 = await get(); ok('прежние обложки вернулись', t2.cover === t0.cover && !t2.coverBack, r3 + r4);
  const r5 = await call('coverSet', t0.id, 'f', await pic('#0a3'), true); await sleep(700); const { readdirSync } = await import('node:fs'); console.log('STUDIO папка', readdirSync(DIR).join(', ')); ok('обложка записана в папку', readdirSync(DIR).length === 3, r5);
  const r6 = await call('coverReset', t0.id, 'f'); await sleep(700); console.log('STUDIO папка после возврата', readdirSync(DIR).join(', ')); ok('папка как была', readdirSync(DIR).length === 2 && readdirSync(DIR).includes('folder.png'), r6); }
// запасной <audio> (отрывки викторины): на Windows адрес идёт через http://….localhost — должен открыться и играть
{ const id = (await inv('local_list')).tracks[0].file; const r = await page.evaluate(async (id) => { const a = new Audio('http://pulsefile.localhost/a/' + id); a.volume = 0.01; const e = await Promise.race([a.play().then(() => 'играет', (x) => 'сбой ' + x.name + ' ' + (a.error ? a.error.code : '')), new Promise((f) => setTimeout(() => f('нет ответа'), 8000))]); await new Promise((f) => setTimeout(f, 700)); const t = a.currentTime; a.pause(); return [e, t, a.duration]; }, id); ok('запасной звук через <audio>', r[0] === 'играет' && r[1] > 0, JSON.stringify(r)); }
await press(/^Запись$/, '.sn-t'); await sleep(1200); ok('значки окна тёмные на светлом', await page.evaluate(() => document.documentElement.classList.contains('st-light'))); ok('окно записи', await page.evaluate(() => !!document.querySelector('.rc'))); await shot('запись');
const csp = errs.filter((e) => /pulsefile|Content Security/.test(e)); ok('окно не запрещает свои обложки', !csp.length, csp.slice(0, 2).join(' | '));
console.log('STUDIO прочие ошибки', JSON.stringify(errs.slice(0, 8)));
await br.close().catch(() => {}); process.exit(bad ? 1 : 0);
