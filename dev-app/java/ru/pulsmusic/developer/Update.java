package ru.pulsmusic.developer;

import android.content.Context;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;

/** Обновление сервера лежит в ветке dev-server; скачивается, только когда изменилось. */
final class Update {
    static final String URL = "https://raw.githubusercontent.com/oqelon/pulsmusic.develop/dev-server/server.pak";
    static byte[] all(InputStream in) throws Exception { ByteArrayOutputStream o = new ByteArrayOutputStream(); byte[] b = new byte[16384]; int n; while ((n = in.read(b)) > 0) { o.write(b, 0, n); if (o.size() > 8 << 20) throw new Cf.Err("Файл обновления слишком большой"); } in.close(); return o.toByteArray(); }
    static byte[] key(Context c) throws Exception { String s; try { s = new String(all(c.getAssets().open("k")), "UTF-8").trim(); } catch (java.io.IOException e) { throw new Cf.Err("В этой сборке нет ключа обновлений"); } byte[] o = new byte[32]; for (int i = 0; i < 32; i++) o[i] = (byte) Integer.parseInt(s.substring(i * 2, i * 2 + 2), 16); return o; }
    /** null — обновлений ещё не было */
    static synchronized Pak fetch(Context c) throws Exception {
        byte[] key = key(c), pub = android.util.Base64.decode(Pak.PUB, 0); File f = new File(c.getFilesDir(), "server.pak"); android.content.SharedPreferences s = c.getSharedPreferences("upd", 0); HttpURLConnection h = null; int st = 0;
        try {
            h = (HttpURLConnection) new URL(URL).openConnection(); h.setConnectTimeout(15000); h.setReadTimeout(20000); if (f.exists()) h.setRequestProperty("If-None-Match", s.getString("e", "")); st = h.getResponseCode();
            if (st == 200) { byte[] b = all(h.getInputStream()); Pak p = Pak.open(b, pub, key); if (older(c, p, f, pub, key)) return Pak.open(all(new FileInputStream(f)), pub, key); File t = new File(c.getFilesDir(), "server.tmp"); FileOutputStream o = new FileOutputStream(t); o.write(b); o.close(); if (!t.renameTo(f)) throw new Cf.Err("Не хватило места на телефоне"); String e = h.getHeaderField("ETag"); s.edit().putString("e", e == null ? "" : e).apply(); return p; }
        } catch (java.io.IOException e) { } finally { if (h != null) h.disconnect(); }
        if (f.exists()) return Pak.open(all(new FileInputStream(f)), pub, key); if (st == 404) return null; throw new Cf.Err("Нет связи с GitHub");
    }
    /** подписанный, но более старый файл не принимаем */
    static boolean older(Context c, Pak p, File f, byte[] pub, byte[] key) { try { return f.exists() && ((Number) Pak.open(all(new FileInputStream(f)), pub, key).v.get("at")).doubleValue() > ((Number) p.v.get("at")).doubleValue(); } catch (Exception e) { return false; } }
}
