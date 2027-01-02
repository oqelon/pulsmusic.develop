package ru.pulsmusic.developer;
import java.nio.file.*; import java.util.*;
public class T {
    static int bad = 0; static String M;
    static void ok(String n, boolean v, Object x) { if (!v) bad++; System.out.println((v ? "ДА  " : "НЕТ ") + n + (x == null ? "" : "  [" + x + "]")); }
    static void mode(String j) throws Exception { Cf.http("POST", M + "/mode", null, "application/json", j.getBytes("UTF-8"), 5000); }
    static Map<String, Object> st() throws Exception { return Json.map(Json.read(new String((byte[]) Cf.http("GET", M + "/state", null, null, null, 5000)[1], "UTF-8"))); }
    static Cf cf(String k) { Cf c = new Cf(M, M, k, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"); c.wait = 20; c.limit = 900; return c; }
    static String err(java.util.concurrent.Callable<?> f) { try { f.call(); return ""; } catch (Exception e) { return e instanceof Cf.Err ? e.getMessage() : "ЧУЖАЯ ОШИБКА " + e; } }
    static byte[] hex(String s) { byte[] o = new byte[s.length() / 2]; for (int i = 0; i < o.length; i++) o[i] = (byte) Integer.parseInt(s.substring(i * 2, i * 2 + 2), 16); return o; }
    public static void main(String[] a) throws Exception {
        M = a[0]; byte[] f = Files.readAllBytes(Paths.get(a[1])), key = hex(new String(Files.readAllBytes(Paths.get(a[2]))).trim()), pub = Base64.getDecoder().decode(Pak.PUB); String K = "kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk";
        Pak p = Pak.open(f, pub, key); ok("файл открыт", p.ver().matches("\\d+\\.\\d+\\.\\d+") && Json.list(p.v.get("bindings")).size() == 10, p.ver());
        for (int i : new int[]{0, 5, 90, f.length - 1}) { byte[] g = f.clone(); g[i] ^= 1; ok("испорчен байт " + i + ": отказ", err(() -> Pak.open(g, pub, key)).length() > 5, null); }
        Cf z = cf(K); z.acc = ""; ok("аккаунт найден сам", z.find().startsWith("aaaa"), null); ok("чужой ключ", err(() -> cf("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz").find()).contains("не подходит"), null); ok("мусор вместо ключа", err(() -> cf("привет").find()).contains("не похоже"), null);
        List<String> L = new ArrayList<>(); mode("{\"lag\":4}"); String prev = cf(K).deploy(p, L::add); Map<String, Object> s = st(); String log = Json.str(s.get("log"));
        ok("обычная выкладка: только код", log.contains("PUT") && log.contains("/content") && !log.contains("bindings_inherit") && L.toString().equals("[check, load, wait]"), L); ok("прошлая версия запомнена", prev.startsWith("00000001"), null); ok("подпись у выкладки", Json.str(Json.map(Json.list(s.get("deps")).get(0)).get("note")).contains(p.ver()), null); ok("код доехал целиком", ((Number) s.get("codeLen")).intValue() > 100000, s.get("codeLen"));
        ok("список версий", cf(K).list().size() == 2, null); cf(K).back(prev, x -> { }); ok("возврат", Json.str(Json.map(Json.list(st().get("deps")).get(0)).get("id")).startsWith("00000001"), null); ok("возврат к чужой версии", err(() -> { cf(K).back("../x", x -> { }); return 0; }).contains("не найдена"), null);
        mode("{\"bad\":true}"); L.clear(); String e = err(() -> cf(K).deploy(p, L::add)); ok("новая не запустилась → сама вернулась прошлая", e.contains("вернул прошлую. Сервер работает") && L.contains("undo") && Json.str(Json.map(Json.list(st().get("deps")).get(0)).get("id")).startsWith("00000001"), e);
        mode("{\"tag\":\"v5\",\"names\":[\"COUNTER\",\"ALIGNS\",\"DIR\",\"HUB\",\"CHAT\",\"ROOM\",\"DNA\",\"DNAIX\",\"VAULT\",\"TG_TOKEN\"]}"); cf(K).deploy(p, x -> { }); s = st(); Map<String, Object> m = Json.map(s.get("meta")); ok("новое хранилище: прежние наследуются, шаг один", Json.str(s.get("log")).contains("bindings_inherit=strict") && Json.write(m.get("migrations")).equals("{\"old_tag\":\"v5\",\"new_tag\":\"v6\",\"steps\":[{\"new_sqlite_classes\":[\"Stats\"]}]}") && Json.write(m.get("bindings")).contains("{\"type\":\"inherit\",\"name\":\"TG_TOKEN\"}"), Json.write(m.get("migrations")));
        mode("{\"tag\":\"v9\"}"); ok("сервер новее обновления: не трогаем", err(() -> cf(K).deploy(p, x -> { })).contains("новее") && !Json.str(st().get("log")).contains("PUT"), null);
        mode("{}"); cf(K).secret("STATS_KEY", "AB12"); ok("код статистики", Json.write(st().get("secrets")).contains("AB12"), null);
        Cf off = new Cf("http://127.0.0.1:1", "http://127.0.0.1:1", K, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"); ok("нет интернета", err(() -> off.deploy(p, x -> { })).equals(Cf.LOST), null);
        System.out.println(bad == 0 ? "все проверки пройдены" : "НЕ ПРОШЛО: " + bad); System.exit(bad);
    }
}
