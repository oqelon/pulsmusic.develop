package ru.pulsmusic.stats;

import android.app.Activity;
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

/** «Пульс Статистика»: экраны — assets/index.html, цифры — с сервера «Пульса» по коду и с GitHub. */
public class MainActivity extends Activity {
    WebView web; float top, bottom;

    static SharedPreferences store(android.content.Context c) { return c.getSharedPreferences("s", MODE_PRIVATE); }

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        if (Build.VERSION.SDK_INT >= 30) getWindow().setDecorFitsSystemWindows(false);
        else getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        if (Build.VERSION.SDK_INT >= 29) getWindow().setNavigationBarContrastEnforced(false);
        web = new WebView(this); web.setBackgroundColor(Color.rgb(10, 10, 10)); web.setOverScrollMode(View.OVER_SCROLL_NEVER); web.setVerticalScrollBarEnabled(false);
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
    @Override protected void onResume() { super.onResume(); web.onResume(); web.evaluateJavascript("window.wake&&wake()", null); }
    @Override protected void onPause() { super.onPause(); web.onPause(); }
    @Override public void onBackPressed() { web.evaluateJavascript("window.back&&back()", r -> { if (!"true".equals(r)) moveTaskToBack(true); }); }

    class Bridge {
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
