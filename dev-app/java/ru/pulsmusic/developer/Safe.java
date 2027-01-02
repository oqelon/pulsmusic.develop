package ru.pulsmusic.developer;

import android.content.Context;
import android.content.SharedPreferences;
import android.os.Build;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/** Ключ Cloudflare: шифр — в защищённом хранилище Android, сработает только в ближайшие две минуты после отпечатка или кода. */
final class Safe {
    static class Lost extends Exception { }
    static final String A = "cf";
    static SharedPreferences p(Context c) { return c.getSharedPreferences("safe", Context.MODE_PRIVATE); }
    static boolean has(Context c) { return p(c).contains("v"); }
    static void drop(Context c) { p(c).edit().clear().commit(); try { KeyStore k = KeyStore.getInstance("AndroidKeyStore"); k.load(null); k.deleteEntry(A); } catch (Exception e) { } }
    static void write(Context c, String t) throws Exception {
        drop(c); KeyGenParameterSpec.Builder b = new KeyGenParameterSpec.Builder(A, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT).setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).setUserAuthenticationRequired(true);
        if (Build.VERSION.SDK_INT >= 30) b.setUserAuthenticationParameters(120, KeyProperties.AUTH_DEVICE_CREDENTIAL | KeyProperties.AUTH_BIOMETRIC_STRONG); else b.setUserAuthenticationValidityDurationSeconds(120);
        KeyGenerator g = KeyGenerator.getInstance("AES", "AndroidKeyStore"); g.init(b.build()); SecretKey k = g.generateKey(); Cipher x = Cipher.getInstance("AES/GCM/NoPadding"); x.init(Cipher.ENCRYPT_MODE, k); byte[] v = x.doFinal(t.getBytes("UTF-8"));
        p(c).edit().putString("i", Base64.encodeToString(x.getIV(), Base64.NO_WRAP)).putString("v", Base64.encodeToString(v, Base64.NO_WRAP)).commit();
    }
    static String read(Context c) throws Exception {
        if (!has(c)) throw new Lost(); KeyStore s = KeyStore.getInstance("AndroidKeyStore"); s.load(null); SecretKey k = (SecretKey) s.getKey(A, null); if (k == null) throw new Lost();
        Cipher x = Cipher.getInstance("AES/GCM/NoPadding"); try { x.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(128, Base64.decode(p(c).getString("i", ""), 0))); } catch (android.security.keystore.KeyPermanentlyInvalidatedException e) { throw new Lost(); }   // блокировку экрана меняли — ключ нужен заново
        return new String(x.doFinal(Base64.decode(p(c).getString("v", ""), 0)), "UTF-8");
    }
}
