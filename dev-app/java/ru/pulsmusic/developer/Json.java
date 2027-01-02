package ru.pulsmusic.developer;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Маленький разбор JSON без Android — чтобы выкладку сервера можно было проверять обычными тестами. */
final class Json {
    private final String s; private int i;
    private Json(String s) { this.s = s; }
    static Object read(String t) { Json j = new Json(t); Object v = j.val(0); j.sp(); if (j.i != t.length()) throw new IllegalArgumentException("json"); return v; }
    private void sp() { while (i < s.length() && s.charAt(i) <= ' ') i++; }
    private Object val(int d) {
        if (d > 60) throw new IllegalArgumentException("json"); sp(); char c = s.charAt(i);
        if (c == '{') { Map<String, Object> m = new LinkedHashMap<>(); i++; sp(); if (s.charAt(i) == '}') { i++; return m; } while (true) { sp(); String k = str(); sp(); if (s.charAt(i++) != ':') throw new IllegalArgumentException("json"); m.put(k, val(d + 1)); sp(); char e = s.charAt(i++); if (e == '}') return m; if (e != ',') throw new IllegalArgumentException("json"); } }
        if (c == '[') { List<Object> l = new ArrayList<>(); i++; sp(); if (s.charAt(i) == ']') { i++; return l; } while (true) { l.add(val(d + 1)); sp(); char e = s.charAt(i++); if (e == ']') return l; if (e != ',') throw new IllegalArgumentException("json"); } }
        if (c == '"') return str();
        int a = i; while (i < s.length() && ",]} \n\r\t".indexOf(s.charAt(i)) < 0) i++; String w = s.substring(a, i);
        return w.equals("true") ? Boolean.TRUE : w.equals("false") ? Boolean.FALSE : w.equals("null") ? null : (Object) Double.valueOf(w);
    }
    private String str() {
        if (s.charAt(i++) != '"') throw new IllegalArgumentException("json"); StringBuilder b = new StringBuilder();
        while (true) { char c = s.charAt(i++); if (c == '"') return b.toString(); if (c != '\\') { b.append(c); continue; } c = s.charAt(i++); if (c == 'u') { b.append((char) Integer.parseInt(s.substring(i, i + 4), 16)); i += 4; } else b.append(c == 'n' ? '\n' : c == 't' ? '\t' : c == 'r' ? '\r' : c == 'b' ? '\b' : c == 'f' ? '\f' : c); }
    }
    static String write(Object v) {
        if (v == null) return "null"; StringBuilder b = new StringBuilder();
        if (v instanceof Map) { b.append('{'); for (Map.Entry<?, ?> e : ((Map<?, ?>) v).entrySet()) { if (b.length() > 1) b.append(','); b.append(write(String.valueOf(e.getKey()))).append(':').append(write(e.getValue())); } return b.append('}').toString(); }
        if (v instanceof List) { b.append('['); for (Object o : (List<?>) v) { if (b.length() > 1) b.append(','); b.append(write(o)); } return b.append(']').toString(); }
        if (v instanceof Double && (Double) v == Math.rint((Double) v) && Math.abs((Double) v) < 1e15) return String.valueOf(((Double) v).longValue());
        if (v instanceof Number || v instanceof Boolean) return String.valueOf(v);
        b.append('"'); for (char c : String.valueOf(v).toCharArray()) { if (c == '"' || c == '\\') b.append('\\').append(c); else if (c < ' ' || c == '\u2028' || c == '\u2029' || c == '<') b.append(String.format("\\u%04x", (int) c)); else b.append(c); } return b.append('"').toString();
    }
    @SuppressWarnings("unchecked") static Map<String, Object> map(Object o) { return o instanceof Map ? (Map<String, Object>) o : new LinkedHashMap<>(); }
    @SuppressWarnings("unchecked") static List<Object> list(Object o) { return o instanceof List ? (List<Object>) o : new ArrayList<>(); }
    static String str(Object o) { return o == null ? "" : String.valueOf(o); }
    static Map<String, Object> of(Object... kv) { Map<String, Object> m = new LinkedHashMap<>(); for (int i = 0; i < kv.length; i += 2) m.put((String) kv[i], kv[i + 1]); return m; }
}
