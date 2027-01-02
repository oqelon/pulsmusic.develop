package ru.pulsmusic.developer;
/** Только для проверки в эмуляторе (в приложение не входит): шифрование ключа после кода телефона. */
public class SafeTest extends android.app.Activity {
    @Override protected void onCreate(android.os.Bundle b) { super.onCreate(b); startActivityForResult(((android.app.KeyguardManager) getSystemService(KEYGUARD_SERVICE)).createConfirmDeviceCredentialIntent("Проверка", "код"), 1); }
    @Override protected void onActivityResult(int q, int r, android.content.Intent i) {
        String o; try { String t = "проверка-Ab_12"; Safe.write(this, t); boolean same = t.equals(Safe.read(this)), plain = Safe.p(this).getString("v", "").contains("Ab_12"); Safe.drop(this); boolean lost = false; try { Safe.read(this); } catch (Safe.Lost e) { lost = true; } o = same && !plain && lost ? "ДА" : "НЕТ " + same + plain + lost; } catch (Throwable e) { o = "НЕТ " + e; }
        android.util.Log.i("PULSDEV", "сейф " + o + " ответ " + r); new Thread(() -> {
            String d; try {
                Pak p = Pak.open(Update.all(getAssets().open("t.pak")), Update.all(getAssets().open("t.pub")), Update.all(getAssets().open("t.key"))); String M = "http://10.0.2.2:8787"; StringBuilder st = new StringBuilder(); char[] k = new char[40]; java.util.Arrays.fill(k, 'k'); Cf c = new Cf(M, M, new String(k), ""); c.wait = 300; c.limit = 15000;
                c.find(); String prev = c.deploy(p, x -> st.append(x).append(' ')); int n = c.list().size(); c.back(prev, x -> { }); d = (p.ver().equals("9.9.9") && st.toString().equals("check load wait ") && n == 2 ? "ДА " : "НЕТ ") + st + n;
            } catch (Throwable e) { d = "НЕТ " + e; }
            android.util.Log.i("PULSDEV", "обновление сервера " + d);
        }).start(); finish();
    }
}
