package ru.pulsmusic.developer;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Сервер «Пульса» на Cloudflare: выложить код, посмотреть прошлые версии, вернуть одну из них. Без Android — проверяется в test/. */
final class Cf {
    static class Err extends Exception { final int code; Err(String m) { this(m, 0); } Err(String m, int c) { super(m); code = c; } }
    interface Say { void step(String s); }
    static final String NAME = "pulse-online", LOST = "Нет связи с Cloudflare. Проверьте интернет и попробуйте ещё раз";
    final String api, srv, token; String acc; long wait = 2500, limit = 75000;
    Cf(String api, String srv, String token, String acc) { this.api = api; this.srv = srv; this.token = token; this.acc = acc; }

    // ---------- запросы ----------
    static Object[] http(String m, String u, String auth, String type, byte[] body, int ms) {   // {код, тело, etag}; код 0 — нет связи
        HttpURLConnection h = null;
        try {
            h = (HttpURLConnection) new URL(u).openConnection(); h.setRequestMethod(m); h.setConnectTimeout(ms); h.setReadTimeout(ms); h.setUseCaches(false); h.setInstanceFollowRedirects(false); if (auth != null) h.setRequestProperty("Authorization", "Bearer " + auth);
            if (body != null) { h.setDoOutput(true); h.setRequestProperty("Content-Type", type); h.setFixedLengthStreamingMode(body.length); h.getOutputStream().write(body); h.getOutputStream().close(); }
            int s = h.getResponseCode(); InputStream in = s < 400 ? h.getInputStream() : h.getErrorStream(); ByteArrayOutputStream o = new ByteArrayOutputStream(); byte[] b = new byte[16384]; int n; while (in != null && (n = in.read(b)) > 0) o.write(b, 0, n);
            return new Object[]{s, o.toByteArray()};
        } catch (Exception e) { return new Object[]{0, new byte[0]}; } finally { if (h != null) h.disconnect(); }
    }
    private Object call(String m, String path, String type, byte[] body) throws Exception {
        Object[] r = http(m, api + path, token, type, body, 30000); int s = (Integer) r[0]; if (s == 0) throw new Err(LOST);
        Map<String, Object> v; try { v = Json.map(Json.read(new String((byte[]) r[1], "UTF-8"))); } catch (Exception e) { v = Json.of(); }
        if (s < 300 && !Boolean.FALSE.equals(v.get("success"))) return v.get("result");
        List<Object> er = Json.list(v.get("errors")); String t = er.isEmpty() ? "" : Json.str(Json.map(er.get(0)).get("message"));
        if (s == 401 || s == 403 || (s == 400 && path.startsWith("/user/tokens"))) throw new Err("Ключ Cloudflare не подходит или отключён. Создайте новый", 401);
        if (s == 429) throw new Err("Cloudflare просит подождать. Попробуйте через пару минут", s);
        throw new Err("Cloudflare ответил ошибкой " + s + (t.isEmpty() ? "" : ": " + t), s);
    }
    private Object get(String p) throws Exception { return call("GET", p, null, null); }
    private Object json(String m, String p, Object b) throws Exception { return call(m, p, "application/json", Json.write(b).getBytes("UTF-8")); }
    private String me() { return "/accounts/" + acc + "/workers/scripts/" + NAME; }

    /** ключ подходит? находим аккаунт, в котором лежит сервер */
    String find() throws Exception {
        if (!token.matches("[A-Za-z0-9_-]{30,200}")) throw new Err("Это не похоже на ключ Cloudflare"); List<Object> L = Json.list(get("/accounts?per_page=50")); if (L.isEmpty()) throw new Err("У ключа нет доступа ни к одному аккаунту");
        for (Object a : L) { acc = Json.str(Json.map(a).get("id")); if (!acc.matches("[0-9a-f]{32}")) continue; try { if (script() != null) return acc; } catch (Err e) { if (e.code != 401) throw e; } }
        acc = ""; throw new Err("В этом аккаунте Cloudflare нет сервера «Пульса». Войдите в тот, где он лежит");
    }
    private Map<String, Object> script() throws Exception { for (Object x : Json.list(get("/accounts/" + acc + "/workers/scripts"))) if (NAME.equals(Json.map(x).get("id"))) return Json.map(x); return null; }

    /** прошлые выкладки, первая — та, что работает сейчас: [{ver, at, note}] */
    List<Object> list() throws Exception {
        List<Object> o = new ArrayList<>(); Set<String> was = new HashSet<>();
        for (Object x : Json.list(Json.map(get(me() + "/deployments")).get("deployments"))) {
            Map<String, Object> d = Json.map(x), n = Json.map(d.get("annotations")); List<Object> vs = Json.list(d.get("versions")); if (vs.size() != 1) continue; String id = Json.str(Json.map(vs.get(0)).get("version_id")); if (!id.matches("[0-9a-fA-F-]{36}") || !was.add(id)) continue;
            o.add(Json.of("id", id, "at", Json.str(d.get("created_on")), "note", Json.str(n.get("workers/message")))); if (o.size() == 10) break;
        }
        return o;
    }
    private String current() throws Exception { List<Object> l = list(); return l.isEmpty() ? "" : Json.str(Json.map(l.get(0)).get("id")); }
    private void point(String id, String note) throws Exception { json("POST", me() + "/deployments", Json.of("strategy", "percentage", "versions", Arrays.asList(Json.of("percentage", 100, "version_id", id)), "annotations", Json.of("workers/message", note))); }

    private static byte[] form(String b, String meta, String code) throws Exception {
        ByteArrayOutputStream o = new ByteArrayOutputStream(); String n = "\r\n";
        o.write(("--" + b + n + "Content-Disposition: form-data; name=\"metadata\"" + n + "Content-Type: application/json" + n + n + meta + n + "--" + b + n + "Content-Disposition: form-data; name=\"worker.js\"; filename=\"worker.js\"" + n + "Content-Type: application/javascript+module" + n + n).getBytes("UTF-8"));
        o.write(code.getBytes("UTF-8")); o.write((n + "--" + b + "--" + n).getBytes("UTF-8")); return o.toByteArray();
    }

    /** выложить: код → ждём новый сервер → не ответил — сами возвращаем прошлую версию. Возвращает id прошлой версии */
    String deploy(Pak p, Say say) throws Exception {
        if (!NAME.equals(p.v.get("name"))) throw new Err("Это обновление не для сервера «Пульса»"); String code = Json.str(p.v.get("code")), ver = p.ver(); if (code.length() < 1000 || ver.isEmpty()) throw new Err("Файл обновления повреждён");
        say.step("check"); Map<String, Object> sc = script(); if (sc == null) throw new Err("Сервер не найден в Cloudflare"); String tag = Json.str(sc.get("migration_tag")), prev = current(); if (prev.isEmpty()) throw new Err("Cloudflare не показал текущую версию. Без неё нельзя будет вернуться назад, поэтому ничего не меняю");
        Set<String> has = new HashSet<>(); List<Object> bind = Json.list(Json.map(get(me() + "/settings")).get("bindings")); for (Object b : bind) has.add(Json.str(Json.map(b).get("name")));
        // новые хранилища: шаги после того, что уже применён на сервере
        List<Object> steps = new ArrayList<>(), mg = Json.list(p.v.get("migrations")); int at = -1; String last = ""; for (int i = 0; i < mg.size(); i++) { last = Json.str(Json.map(mg.get(i)).get("tag")); if (last.equals(tag)) at = i; }
        if (at < 0) throw new Err("Хранилища сервера новее этого обновления. Ничего не менял"); for (int i = at + 1; i < mg.size(); i++) steps.add(Json.of("new_sqlite_classes", Json.map(mg.get(i)).get("add")));
        List<Object> add = new ArrayList<>(); for (Object b : Json.list(p.v.get("bindings"))) { Map<String, Object> x = Json.map(b); if (!has.contains(Json.str(x.get("name")))) add.add(Json.of("type", "durable_object_namespace", "name", x.get("name"), "class_name", x.get("cls"))); }
        say.step("load"); String bd = "pulse" + Long.toHexString(System.nanoTime()) + "x", type = "multipart/form-data; boundary=" + bd;
        if (steps.isEmpty() && add.isEmpty()) call("PUT", me() + "/content", type, form(bd, Json.write(Json.of("main_module", "worker.js")), code));   // меняется только код: ключи, хранилища и настройки Cloudflare не трогает
        else {
            List<Object> all = new ArrayList<>(); for (String n : has) all.add(Json.of("type", "inherit", "name", n)); all.addAll(add);   // всё прежнее наследуется как есть; не нашлось — Cloudflare откажет целиком
            Map<String, Object> m = Json.of("main_module", "worker.js", "compatibility_date", p.v.get("date"), "bindings", all, "annotations", Json.of("workers/message", "Версия " + ver, "workers/tag", ver)); if (!steps.isEmpty()) m.put("migrations", Json.of("old_tag", tag, "new_tag", last, "steps", steps));
            call("PUT", me() + "?bindings_inherit=strict", type, form(bd, Json.write(m), code));
        }
        say.step("wait"); int r = alive(ver); if (r > 0) { try { String now = current(); if (!now.equals(prev)) point(now, "Версия " + ver); } catch (Exception e) { } return prev; }
        if (r < 0) throw new Err("Код загружен, но связь пропала, и проверить сервер не вышло. Откройте этот экран, когда появится интернет");
        say.step("undo"); point(prev, "Возврат: версия " + ver + " не запустилась"); int b = alive("");
        throw new Err(b > 0 ? "Новая версия не запустилась, вернул прошлую. Сервер работает" : "Новая версия не запустилась. Прошлую вернул, но сервер пока не ответил, проверьте через минуту");
    }
    /** 1 — отвечает (и нужной версией), 0 — не отвечает, −1 — у телефона нет интернета */
    private int alive(String ver) throws Exception {
        long end = System.currentTimeMillis() + limit; int good = 0; boolean any = false;
        while (true) {
            Object[] a = http("GET", srv + "/?t=" + System.nanoTime(), null, null, null, 10000), b = http("GET", srv + "/online?t=" + System.nanoTime(), null, null, null, 10000), c = http("GET", srv + "/st/now?t=" + System.nanoTime(), null, null, null, 10000); any |= (Integer) a[0] != 0;
            boolean ok = (Integer) a[0] == 200 && (Integer) b[0] == 200 && (Integer) c[0] > 0 && (Integer) c[0] < 500; if (ok && !ver.isEmpty()) try { ok = ver.equals(Json.map(Json.read(new String((byte[]) a[1], "UTF-8"))).get("v")); } catch (Exception e) { ok = false; }
            good = ok ? good + 1 : 0; if (good >= 3) return 1;   // три раза подряд: версия расходится по серверам Cloudflare не мгновенно
            if (System.currentTimeMillis() > end) return any ? 0 : -1; Thread.sleep(wait);
        }
    }
    void back(String id, Say say) throws Exception {
        if (!id.matches("[0-9a-fA-F-]{36}")) throw new Err("Версия не найдена"); say.step("load"); point(id, "Возврат из «Пульс Developer»"); say.step("wait"); int r = alive(""); if (r == 0) throw new Err("Версия включена, но сервер пока не отвечает. Проверьте через минуту"); if (r < 0) throw new Err("Версия включена, но связь пропала. Проверьте, когда появится интернет");
    }
    void secret(String k, String v) throws Exception { json("PUT", me() + "/secrets", Json.of("name", k, "text", v, "type", "secret_text")); }
}
