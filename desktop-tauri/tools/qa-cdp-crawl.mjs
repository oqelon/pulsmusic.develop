// Обход интерфейса НАСТОЯЩЕЙ программы на Windows (WebView2) через протокол отладки — только для проверки в CI.
// Программа запускается с WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222; скрипт подключается,
// проходит «Продолжить без входа» и шаги настройки, затем на каждом разделе боковой панели нажимает каждый видимый
// элемент (настоящий клик мышью), после каждого — Escape и раздел заново. Ошибки JS, «нет реакции», перекрытые
// элементы — в сводку QA {...}; снимки разделов — строками SHOT (файлы сборки из среды разработчика не скачать).
//   node qa-cdp-crawl.mjs [элементов на раздел]
import { chromium } from 'playwright-core';
const LIM = +(process.argv[2] || 40);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let br = null;
for (let i = 0; i < 40 && !br; i++) { try { br = await chromium.connectOverCDP('http://127.0.0.1:9222'); } catch { await sleep(1500); } }
if (!br) { console.log('QA {"error":"нет подключения к WebView2"}'); process.exit(0); }
const page = br.contexts()[0].pages().find((p) => !/devtools/.test(p.url())) || br.contexts()[0].pages()[0];
const errs = []; page.on('pageerror', (e) => errs.push('[pageerror] ' + (e.message || '').slice(0, 300))); page.on('console', (m) => { if (m.type() === 'error') errs.push('[console] ' + m.text().slice(0, 300)); });
const noise = (s) => /Failed to load resource|net::ERR|favicon|ResizeObserver loop/.test(s);
const shot = async (n) => { try { const b = await page.screenshot({ type: 'jpeg', quality: 60 }); const e = b.toString('base64'); for (let i = 0; i < e.length; i += 4000) console.log('SHOT', n, e.slice(i, i + 4000)); } catch {} };
await sleep(4000);
const clickText = async (re) => { const ok = await page.evaluate((src) => { const r = new RegExp(src); const e = [...document.querySelectorAll('button, a, [role=button]')].find((x) => r.test((x.getAttribute('aria-label') || '') + ' ' + x.innerText)); if (e) { e.setAttribute('data-qa', 'go'); return true; } return false; }, re.source); if (ok) { await page.click('[data-qa=go]', { timeout: 3000 }).catch(() => {}); await sleep(1500); } return ok; };
await shot('00-start');
await clickText(/Продолжить без входа/);
for (let i = 0; i < 8; i++) { if (!(await clickText(/^\s*(Пропустить|Дальше|Готово|Начать слушать)/))) break; }
await shot('01-после-входа');
const SEL = 'button, a[href], [role=button], [role=tab], [role=switch], [role=menuitem], [role=checkbox], input, select, textarea';
const sig = () => page.evaluate(() => { const m = document.querySelector('.main'); const t = (m ? m.innerText : document.body.innerText) || ''; const a = document.querySelector('audio');
  return [t.length, t.slice(0, 3000).split('').reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7), document.querySelectorAll('[role=dialog], .tsheet, .sheet, .modal, [role=menu], .menu').length, a ? a.paused : '', [...document.querySelectorAll('[aria-pressed],[aria-checked],[aria-selected],[aria-expanded]')].map((e) => e.getAttribute('aria-pressed') + e.getAttribute('aria-checked') + e.getAttribute('aria-selected') + e.getAttribute('aria-expanded')).join(''), document.activeElement ? document.activeElement.tagName : '', document.querySelectorAll('.toast, .isl-msg, [role=status]').length, Object.keys(localStorage).map((k) => (localStorage.getItem(k) || '').length).join(','), m ? m.scrollTop : 0].join('|'); });
const list = (scope) => page.evaluate(([SEL, scope]) => { const vis = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 2 && r.height > 2 && s.visibility !== 'hidden' && +s.opacity > 0.05 && !e.disabled && !e.closest('[aria-hidden="true"]'); };
  const m = document.querySelector('.main'); const seen = {};
  return [...document.querySelectorAll(SEL)].filter(vis).filter((e) => (scope === 'side' ? e.closest('nav.side, .side') : m && m.contains(e))).map((e) => { const lab = (e.getAttribute('aria-label') || e.getAttribute('title') || e.innerText || e.getAttribute('placeholder') || '').replace(/\s+/g, ' ').trim().slice(0, 50); const k = e.tagName + '|' + lab; seen[k] = (seen[k] || 0) + 1; return { key: k + '#' + seen[k], lab, tag: e.tagName, type: e.type || '' }; }); }, [SEL, scope]);
const mark = (key, scope) => page.evaluate(([SEL, key, scope]) => { const vis = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 2 && r.height > 2 && s.visibility !== 'hidden' && +s.opacity > 0.05 && !e.disabled && !e.closest('[aria-hidden="true"]'); };
  document.querySelectorAll('[data-qa]').forEach((e) => e.removeAttribute('data-qa')); const m = document.querySelector('.main'); const seen = {};
  for (const e of [...document.querySelectorAll(SEL)].filter(vis).filter((e) => (scope === 'side' ? e.closest('nav.side, .side') : m && m.contains(e)))) { const lab = (e.getAttribute('aria-label') || e.getAttribute('title') || e.innerText || e.getAttribute('placeholder') || '').replace(/\s+/g, ' ').trim().slice(0, 50); const k = e.tagName + '|' + lab; seen[k] = (seen[k] || 0) + 1; if (k + '#' + seen[k] === key) { e.setAttribute('data-qa', '1'); e.scrollIntoView({ block: 'center' }); return true; } } return false; }, [SEL, key, scope]);
const DANGER = /Выйти|Удалить аккаунт|Сбросить|Стереть|Удалить все|Забыть|Закрыть программу|Выход/;
const sections = (await list('side')).filter((x) => x.lab && !DANGER.test(x.lab));
const out = { sections: [], items: [], errors: [] };
const open = async (s) => { for (let i = 0; i < 2; i++) { await page.keyboard.press('Escape').catch(() => {}); await sleep(120); } if (await mark(s.key, 'side')) { await page.click('[data-qa]', { timeout: 3000 }).catch(() => page.evaluate(() => document.querySelector('[data-qa]').click())); await sleep(1400); } };
for (const s of sections) {
  await open(s); const items = await list('main'); out.sections.push({ s: s.lab, n: items.length }); await shot('sec-' + s.lab.slice(0, 20));
  for (const it of items.slice(0, LIM)) {
    if (DANGER.test(it.lab) || it.type === 'file') { out.items.push([s.lab, it.lab, 'пропущено']); continue; }
    await open(s); if (!(await mark(it.key, 'main'))) { out.items.push([s.lab, it.lab, 'исчез']); continue; }
    const e0 = errs.length; const b = await sig(); let how = 'клик';
    if (it.tag === 'INPUT' && /text|search|^$/.test(it.type)) { await page.fill('[data-qa]', 'тест Test 123', { timeout: 2000 }).catch(() => {}); await page.keyboard.press('Enter').catch(() => {}); how = 'ввод'; }
    else { try { await page.click('[data-qa]', { timeout: 2500 }); } catch (e) { how = 'перекрыт→js'; await page.evaluate(() => { const x = document.querySelector('[data-qa]'); x && x.click(); }); } }
    await sleep(1000); const a = await sig(); const ne = errs.slice(e0).filter((x) => !noise(x));
    out.items.push([s.lab, it.lab, ne.length ? 'ОШИБКА ' + ne[0] : a !== b ? 'ok' : 'нет реакции', how]);
  }
}
out.errors = errs.filter((x) => !noise(x)).slice(0, 40);
const c = (st) => out.items.filter((x) => String(x[2]).startsWith(st)).length;
out.total = out.items.length; out.ok = c('ok'); out.noreact = c('нет реакции'); out.err = c('ОШИБКА'); out.covered = out.items.filter((x) => x[3] === 'перекрыт→js').length;
await shot('99-конец');
console.log('QA ' + JSON.stringify(out));
await br.close().catch(() => {});
process.exit(0);
