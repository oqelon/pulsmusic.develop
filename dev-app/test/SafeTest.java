package ru.pulsmusic.developer;
/** Только для проверки в эмуляторе (в приложение не входит): шифрование ключа после кода телефона. */
public class SafeTest extends android.app.Activity {
    @Override protected void onCreate(android.os.Bundle b) { super.onCreate(b); startActivityForResult(((android.app.KeyguardManager) getSystemService(KEYGUARD_SERVICE)).createConfirmDeviceCredentialIntent("Проверка", "код"), 1); }
    @Override protected void onActivityResult(int q, int r, android.content.Intent i) {
        String o; try { String t = "проверка-Ab_12"; Safe.write(this, t); boolean same = t.equals(Safe.read(this)), plain = Safe.p(this).getString("v", "").contains("Ab_12"); Safe.drop(this); boolean lost = false; try { Safe.read(this); } catch (Safe.Lost e) { lost = true; } o = same && !plain && lost ? "ДА" : "НЕТ " + same + plain + lost; } catch (Throwable e) { o = "НЕТ " + e; }
        android.util.Log.i("PULSDEV", "сейф " + o + " ответ " + r); finish();
    }
}
