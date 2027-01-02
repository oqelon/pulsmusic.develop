// Собрать обновление сервера для «Пульс Developer»: один файл, код сжат, зашифрован (AES-256-GCM) и подписан (ECDSA P-256).
// node pak.mjs <папка online-server> <версия> <папка ключей> <куда> "что нового" …     Ключей в репозитории нет.
import fs from 'node:fs'; import path from 'node:path'; import zlib from 'node:zlib'; import crypto from 'node:crypto'; import { createRequire } from 'node:module';
const [, , dir, v, keys, out, ...notes] = process.argv; if (!/^\d+\.\d+\.\d+$/.test(v || '') || !notes.length) throw new Error('нужны версия и список изменений');
const es = createRequire(path.join(process.env.ESBUILD_DIR || '/opt/npm-tools', 'x.js'))('esbuild');
const r = es.buildSync({ entryPoints: [path.join(dir, 'worker.js')], bundle: true, format: 'esm', target: 'es2022', write: false, external: ['cloudflare:*', 'node:*'], define: { __SERVER_V__: JSON.stringify(v) }, legalComments: 'none' });
const code = r.outputFiles[0].text, toml = fs.readFileSync(path.join(dir, 'wrangler.toml'), 'utf8'), one = (k) => (toml.match(new RegExp('^' + k + '\\s*=\\s*"([^"]+)"', 'm')) || [])[1];
const bindings = [...toml.matchAll(/\[\[durable_objects\.bindings\]\]\s*name = "(\w+)"\s*class_name = "(\w+)"/g)].map((m) => ({ name: m[1], cls: m[2] }));
const migrations = [...toml.matchAll(/\[\[migrations\]\]\s*tag = "(\w+)"\s*new_sqlite_classes = \[([^\]]*)\]/g)].map((m) => ({ tag: m[1], add: [...m[2].matchAll(/"(\w+)"/g)].map((x) => x[1]) }));
// раздел файла, который мы не умеем переносить, — не выкладываем молча
const left = toml.replace(/\[\[durable_objects\.bindings\]\]\s*name = "\w+"\s*class_name = "\w+"/g, '').replace(/\[\[migrations\]\]\s*tag = "\w+"\s*new_sqlite_classes = \[[^\]]*\]/g, '').split('\n').map((x) => x.replace(/#.*/, '').trim()).filter((x) => x && !/^(name|main|compatibility_date|workers_dev)\s*=/.test(x)); if (left.length) throw new Error('в wrangler.toml новое: ' + left.join(' | '));
for (const b of bindings) if (!new RegExp('export\\s*\\{[^}]*\\b' + b.cls + '\\b').test(code)) throw new Error('класс ' + b.cls + ' не попал в сборку');
const pak = { name: one('name'), v, at: Date.now(), notes, date: one('compatibility_date'), bindings, migrations, code };
const iv = crypto.randomBytes(12), c = crypto.createCipheriv('aes-256-gcm', Buffer.from(fs.readFileSync(path.join(keys, 'server-aes.key'), 'utf8').trim(), 'hex'), iv);
const body = Buffer.concat([Buffer.from('PDS1'), iv, c.update(zlib.gzipSync(Buffer.from(JSON.stringify(pak)), { level: 9 })), c.final(), c.getAuthTag()]), sig = crypto.sign('sha256', body, { key: fs.readFileSync(path.join(keys, 'server-ec.pem'), 'utf8') });
fs.writeFileSync(out, Buffer.concat([Buffer.from([sig.length]), sig, body])); console.log('сервер', v, '·', Math.round(code.length / 1024), 'КБ кода →', Math.round((body.length + sig.length) / 1024), 'КБ ·', bindings.length, 'хранилищ ·', migrations.at(-1).tag);
