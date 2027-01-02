package ru.pulsmusic.developer;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import org.json.JSONArray;
import org.json.JSONObject;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.Calendar;
import java.util.TimeZone;

/** Раз в 15 минут (чаще Android не разрешает): отвечает ли сервер, рекорд онлайна, сбои, итоги дня. */
public class CheckJob extends JobService {
    static final String SRV = "https://pulse-online.pulsmusic.workers.dev";

    static void plan(Context c) {
        JobScheduler j = (JobScheduler) c.getSystemService(JOB_SCHEDULER_SERVICE);
        if (j.getPendingJob(1) == null) j.schedule(new JobInfo.Builder(1, new ComponentName(c, CheckJob.class)).setPeriodic(15 * 60000L).setPersisted(true).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).build());
    }
    @Override public boolean onStartJob(JobParameters p) { new Thread(() -> { try { run(); } catch (Throwable e) { } jobFinished(p, false); }).start(); return true; }
    @Override public boolean onStopJob(JobParameters p) { return false; }

    static String[] get(String u, String code) {   // {код ответа, тело}
        HttpURLConnection h = null;
        try {
            h = (HttpURLConnection) new URL(u).openConnection(); h.setConnectTimeout(12000); h.setReadTimeout(12000); if (code != null) h.setRequestProperty("Authorization", "Bearer " + code);
            int s = h.getResponseCode(); InputStream in = s < 400 ? h.getInputStream() : h.getErrorStream(); ByteArrayOutputStream o = new ByteArrayOutputStream(); byte[] b = new byte[8192]; int n; while (in != null && (n = in.read(b)) > 0) o.write(b, 0, n);
            return new String[]{String.valueOf(s), o.toString("UTF-8")};
        } catch (Exception e) { return new String[]{"0", ""}; } finally { if (h != null) h.disconnect(); }
    }
    boolean on(SharedPreferences s, String k, boolean d) { String v = s.getString("n." + k, ""); return v.isEmpty() ? d : v.equals("1"); }
    void run() throws Exception {
        SharedPreferences s = MainActivity.store(this); String code = s.getString("code", "");
        // вышло обновление сервера — один раз на версию
        try { Pak p = Update.fetch(this); if (p != null && !p.ver().equals(s.getString("sv", "")) && !p.ver().equals(s.getString("told", ""))) { s.edit().putString("told", p.ver()).apply(); if (on(s, "upd", true)) note(5, "Обновление сервера " + p.ver(), "Откройте, чтобы выложить"); } } catch (Exception x) { }
        if (code.isEmpty()) return;
        long t0 = System.currentTimeMillis(); String[] r = get(SRV + "/st/now", code); long ms = System.currentTimeMillis() - t0; int st = Integer.parseInt(r[0]); boolean ok = st > 0 && st < 500;
        // не ответил — проверяем, есть ли вообще интернет: пропавшая связь телефона не считается сбоем сервера
        if (!ok && !get("https://github.com/robots.txt", null)[0].equals("200")) return;
        JSONArray old = new JSONArray(s.getString("log", "[]")), log = new JSONArray(); for (int i = 0; i < old.length(); i++) if (old.getJSONArray(i).getLong(0) > t0 - 7 * 86400000L) log.put(old.get(i)); log.put(new JSONArray().put(t0).put(ok ? 1 : 0).put(ms));
        int fails = ok ? 0 : s.getInt("fails", 0) + 1; SharedPreferences.Editor e = s.edit().putString("log", log.toString()).putInt("fails", fails);
        if (fails == 2 && on(s, "down", true)) note(1, "Сервер Пульса не отвечает", "Две проверки подряд без ответа");
        if (ok && s.getInt("fails", 0) >= 2 && on(s, "down", true)) note(1, "Сервер Пульса снова работает", "Ответил за " + ms + " мс");
        if (st == 200) {
            JSONObject v = new JSONObject(r[1]), now = v.getJSONObject("now"); int n = now.optInt("n"), was = s.getInt("rec", -1), max = Math.max(n, now.optInt("max")), err = v.optInt("err"), day = (int) ((t0 + 3 * 3600000L) / 86400000L), e0 = s.getInt("errDay", 0) == day ? s.getInt("errN", 0) : 0;
            if (was < 0) e.putInt("rec", max); else if (max > was) { e.putInt("rec", max); if (max >= 5 && on(s, "rec", true)) note(2, "Новый рекорд онлайна: " + max, "Прежний " + was); }
            if (err - e0 >= 20 && on(s, "err", true)) note(3, "Много ошибок", "За 15 минут " + (err - e0) + ", за сегодня " + err);
            e.putInt("errDay", day).putInt("errN", err);
            Calendar c = Calendar.getInstance(TimeZone.getTimeZone("Europe/Moscow"));
            if (c.get(Calendar.HOUR_OF_DAY) >= 21 && s.getInt("sumDay", 0) != day && on(s, "sum", false)) {
                String[] q = get(SRV + "/st/data?r=day", code);
                if (q[0].equals("200")) { JSONObject d = new JSONObject(q[1]); e.putInt("sumDay", day); note(4, "Итоги дня", "Заходили " + d.getJSONObject("users").optInt("n") + ", новых " + d.getJSONObject("users").optInt("fresh") + ", сайт открыли " + d.getJSONObject("site").optInt("open")); }
            }
        }
        e.apply();
    }
    void note(int id, String t, String b) {
        NotificationManager m = (NotificationManager) getSystemService(NOTIFICATION_SERVICE); m.createNotificationChannel(new NotificationChannel("s", "Пульс Developer", NotificationManager.IMPORTANCE_DEFAULT));
        PendingIntent p = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        m.notify(id, new Notification.Builder(this, "s").setSmallIcon(R.drawable.note).setColor(0xFF6E56F8).setContentTitle(t).setContentText(b).setContentIntent(p).setAutoCancel(true).build());
    }
}
