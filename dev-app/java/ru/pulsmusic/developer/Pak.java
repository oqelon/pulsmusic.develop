package ru.pulsmusic.developer;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.security.KeyFactory;
import java.security.Signature;
import java.security.spec.X509EncodedKeySpec;
import java.util.Arrays;
import java.util.Map;
import java.util.zip.GZIPInputStream;
import javax.crypto.Cipher;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/** Обновление сервера: [длина подписи][подпись][PDS1][iv 12][шифр]. Сначала проверяется подпись и только потом файл открывается. */
final class Pak {
    static final String PUB = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEdjKiEuSeJNWZgopuMqZrLDBSaYXT3FSKbhk1pojB3SpQvwSdAcrGfDGzOozJLHyimGcR7weSmlQ+6W138FtPQA==";
    final Map<String, Object> v;
    private Pak(Map<String, Object> v) { this.v = v; }
    String ver() { return Json.str(v.get("v")); }

    static Pak open(byte[] f, byte[] pub, byte[] key) throws Exception {
        if (f.length < 120 || f.length > 8 << 20) throw new Cf.Err("Файл обновления повреждён"); int n = f[0] & 255; byte[] sig = Arrays.copyOfRange(f, 1, 1 + n), b = Arrays.copyOfRange(f, 1 + n, f.length);
        Signature s = Signature.getInstance("SHA256withECDSA"); s.initVerify(KeyFactory.getInstance("EC").generatePublic(new X509EncodedKeySpec(pub))); s.update(b); boolean ok; try { ok = s.verify(sig); } catch (Exception e) { ok = false; }
        if (!ok || b[0] != 'P' || b[1] != 'D' || b[2] != 'S' || b[3] != '1') throw new Cf.Err("Подпись обновления не совпала. Файл не от вас, выкладывать его нельзя");
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding"); c.init(Cipher.DECRYPT_MODE, new SecretKeySpec(key, "AES"), new GCMParameterSpec(128, b, 4, 12));
        GZIPInputStream z = new GZIPInputStream(new ByteArrayInputStream(c.doFinal(b, 16, b.length - 16))); ByteArrayOutputStream o = new ByteArrayOutputStream(); byte[] t = new byte[16384]; int k; while ((k = z.read(t)) > 0) o.write(t, 0, k);
        return new Pak(Json.map(Json.read(new String(o.toByteArray(), "UTF-8"))));
    }
}
