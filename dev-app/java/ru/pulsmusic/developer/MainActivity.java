package ru.pulsmusic.developer;

import android.app.Activity;
import android.app.KeyguardManager;
import android.content.Intent;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.WindowInsets;
import android.webkit.JavascriptInterface;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.util.List;

/** «Пульс Developer»: экраны — assets/index.html, цифры — с сервера по коду и с GitHub, выкладка сервера — Cf.java. */
public class MainActivity extends Activity {
    WebView web; float top, bottom;

    static SharedPreferences store(android.content.Context c) { return c.getSharedPreferences("s", MODE_PRIVATE); }

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        if (Build.VERSION.SDK_INT >= 30) getWindow().setDecorFitsSystemWindows(false);
        else getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        if (Build.VERSION.SDK_INT >= 29) getWindow().setNavigationBarContrastEnforced(false);
        web = new WebView(this); web.setBackgroundColor(Color.rgb(7, 7, 7)); web.setOverScrollMode(View.OVER_SCROLL_NEVER); web.setVerticalScrollBarEnabled(false);
        WebSettings s = web.getSettings(); s.setJavaScriptEnabled(true); s.setTextZoom(100); s.setAllowFileAccess(false); s.setAllowContentAccess(false);
        web.addJavascriptInterface(new Bridge(), "N");
        web.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) { return !String.valueOf(r.getUrl()).startsWith("file:///android_asset/"); }
            @Override public void onPageFinished(WebView v, String u) { insets(); }
        });
        web.setOnApplyWindowInsetsListener((v, in) -> {
            float d = getResources().getDisplayMetrics().density; int kb = 0;
            if (Build.VERSION.SDK_INT >= 30) { android.graphics.Insets i = in.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()); top = i.top / d; bottom = i.bottom / d; kb = in.getInsets(WindowInsets.Type.ime()).bottom; }
            else { top = in.getSystemWindowInsetTop() / d; bottom = in.getStableInsetBottom() / d; kb = in.getSystemWindowInsetBottom() > in.getStableInsetBottom() ? in.getSystemWindowInsetBottom() : 0; }
            v.setPadding(0, 0, 0, 0); ((View) v.getParent()).setPadding(0, 0, 0, kb); insets(); return in;
        });
        setContentView(web); web.loadUrl("file:///android_asset/index.html"); CheckJob.plan(this);
    }
    void insets() { web.evaluateJavascript("(function(e){if(e){e.style.setProperty('--st','" + top + "px');e.style.setProperty('--sb','" + bottom + "px')}})(document.documentElement)", null); }
    // ---------- сервер: ключ Cloudflare лежит зашифрованным, открывается отпечатком или кодом телефона ----------
    final java.util.concurrent.ExecutorService work = java.util.concurrent.Executors.newSingleThreadExecutor(); Runnable then; volatile boolean doing;
    void tell(String k, Object v) { String j = Json.write(v); runOnUiThread(() -> web.evaluateJavascript("window.cf&&cf('" + k + "'," + j + ")", null)); }
    void unlock(String why, Runnable r) {   // спрашиваем каждый раз, даже если телефон только что разблокировали
        KeyguardManager g = (KeyguardManager) getSystemService(KEYGUARD_SERVICE); if (!g.isDeviceSecure()) { doing = false; tell("err", "Сначала включите на телефоне блокировку экрана: код, отпечаток или лицо"); return; }
        then = r; startActivityForResult(g.createConfirmDeviceCredentialIntent("Пульс Developer", why), 7);
    }
    @Override protected void onActivityResult(int q, int r, Intent i) { super.onActivityResult(q, r, i); if (q != 7) return; Runnable t = then; then = null; if (r == RESULT_OK && t != null) work.execute(t); else { doing = false; tell("cancel", ""); } }
    interface Job { Object run(Cf c) throws Exception; }
    void job(String done, String why, String token, Job j) {
        if (doing) return; doing = true; runOnUiThread(() -> unlock(why, () -> {
            try { Cf c = new Cf("https://api.cloudflare.com/client/v4", CheckJob.SRV, token != null ? token : Safe.read(this), store(this).getString("acc", "")); tell(done, j.run(c)); }
            catch (Cf.Err e) { tell("err", e.getMessage()); } catch (Safe.Lost e) { Safe.drop(this); tell("nokey", ""); } catch (Throwable e) { tell("err", "Не получилось: " + e.getClass().getSimpleName()); } finally { doing = false; }
        }));
    }
    @Override protected void onResume() { super.onResume(); web.onResume(); web.evaluateJavascript("window.wake&&wake()", null); }
    @Override protected void onPause() { super.onPause(); web.onPause(); }
    @Override public void onBackPressed() { web.evaluateJavascript("window.back&&back()", r -> { if (!"true".equals(r)) moveTaskToBack(true); }); }

    List<Object> vers(Cf c) { try { List<Object> l = c.list(); store(this).edit().putString("vers", Json.write(l)).apply(); return l; } catch (Exception e) { return new java.util.ArrayList<>(); } }

    class Bridge {
        /** есть ли ключ Cloudflare на этом телефоне */
        @JavascriptInterface public boolean has() { return Safe.has(MainActivity.this); }
        @JavascriptInterface public void forget() { Safe.drop(MainActivity.this); store(MainActivity.this).edit().remove("acc").remove("vers").apply(); }
        @JavascriptInterface public void open(String u) { if (u.startsWith("https://dash.cloudflare.com/")) runOnUiThread(() -> { try { startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(u))); } catch (Exception e) { } }); }
        @JavascriptInterface public void check() { new Thread(() -> { try { Pak p = Update.fetch(MainActivity.this); tell("upd", p == null ? "" : Json.of("v", p.ver(), "at", p.v.get("at"), "notes", p.v.get("notes"))); } catch (Exception e) { tell("upderr", e instanceof Cf.Err ? e.getMessage() : "Не вышло проверить обновление"); } }).start(); }
        @JavascriptInterface public void connect(String t) { String k = t.trim(); job("key", "Подтвердите, чтобы сохранить ключ Cloudflare", k, c -> { String a = c.find(); Safe.write(MainActivity.this, k); store(MainActivity.this).edit().putString("acc", a).apply(); List<Object> l = vers(c); return l; }); }
        @JavascriptInterface public void deploy() { job("done", "Подтвердите обновление сервера", null, c -> { Pak p = Update.fetch(MainActivity.this); if (p == null) throw new Cf.Err("Обновление не найдено"); c.deploy(p, s -> tell("step", s)); store(MainActivity.this).edit().putString("sv", p.ver()).apply(); vers(c); return p.ver(); }); }
        @JavascriptInterface public void rollback(String id) { job("back", "Подтвердите возврат прошлой версии", null, c -> { c.back(id, s -> tell("step", s)); vers(c); return ""; }); }
        @JavascriptInterface public void list() { job("vers", "Подтвердите, чтобы посмотреть версии сервера", null, c -> vers(c)); }
        /** новый код статистики: создаём сами, прежний перестаёт действовать */
        @JavascriptInterface public void newCode() { job("code", "Подтвердите создание кода статистики", null, c -> {
            byte[] b = new byte[12]; new java.security.SecureRandom().nextBytes(b); StringBuilder o = new StringBuilder(); for (byte x : b) o.append(String.format("%02X", x)); c.secret("STATS_KEY", o.toString());
            for (int i = 0; i < 20; i++) { Thread.sleep(1500); if (CheckJob.get(CheckJob.SRV + "/st/now", o.toString())[0].equals("200")) break; } store(MainActivity.this).edit().putString("code", o.toString()).apply(); return ""; }); }
        @JavascriptInterface public String get(String k) { return store(MainActivity.this).getString(k, ""); }
        @JavascriptInterface public void set(String k, String v) { SharedPreferences.Editor e = store(MainActivity.this).edit(); if (v == null || v.isEmpty()) e.remove(k); else e.putString(k, v); e.apply(); }
        @JavascriptInterface public void tick() { web.post(() -> web.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)); }
        @JavascriptInterface public void ask() { runOnUiThread(() -> { if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS") != 0) requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"}, 1); }); }
        @JavascriptInterface public void copy(String t) { runOnUiThread(() -> ((ClipboardManager) getSystemService(CLIPBOARD_SERVICE)).setPrimaryClip(ClipData.newPlainText("Пульс", t))); }
        @JavascriptInterface public String paste() {
            final String[] o = {""}; final java.util.concurrent.CountDownLatch l = new java.util.concurrent.CountDownLatch(1);
            runOnUiThread(() -> { try { ClipData c = ((ClipboardManager) getSystemService(CLIPBOARD_SERVICE)).getPrimaryClip(); if (c != null && c.getItemCount() > 0) o[0] = String.valueOf(c.getItemAt(0).coerceToText(MainActivity.this)); } catch (Exception e) { } l.countDown(); });
            try { l.await(1, java.util.concurrent.TimeUnit.SECONDS); } catch (InterruptedException e) { } return o[0];
        }
    }
}
