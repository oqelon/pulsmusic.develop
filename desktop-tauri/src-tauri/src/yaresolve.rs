// 21.12 Ссылка на звук трека Яндекса силами самой программы — для очереди движка, пока окно стоит
// (свёрнутое приложение Android окну почти не даёт времени). То же, что fileInfo() в yandex.js: подписанный запрос
// get-file-info (HMAC-SHA256 ключом LYR_KEY от склеенных параметров без запятых, без последнего символа base64),
// затем ссылки и ключ регистрируются в yastream → адрес pulseya://. Токен приходит от окна вместе с очередью,
// уходит только на api.music.yandex.net и в журнал не пишется.
use sha2::{Digest, Sha256};

const LYR_KEY: &[u8] = b"p93jhgh689SBReK6ghtw62";
const CODECS: &str = "flac,flac-mp4,mp3,aac,he-aac,aac-mp4,he-aac-mp4";

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 { k[..32].copy_from_slice(&Sha256::digest(key)); } else { k[..key.len()].copy_from_slice(key); }
    let (mut ip, mut op) = ([0x36u8; 64], [0x5cu8; 64]);
    for i in 0..64 { ip[i] ^= k[i]; op[i] ^= k[i]; }
    let inner = Sha256::new().chain_update(ip).chain_update(msg).finalize();
    Sha256::new().chain_update(op).chain_update(inner).finalize().into()
}

pub fn b64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity((b.len() + 2) / 3 * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(A[(n >> 18) as usize & 63] as char);
        s.push(A[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    s
}

/// подпись запроса get-file-info (как в yandex.js)
pub fn sign(ts: u64, track: &str, q: &str) -> String {
    let msg = format!("{ts}{track}{q}{CODECS}encraw").replace(',', "");
    let mut s = b64(&hmac_sha256(LYR_KEY, msg.as_bytes()));
    s.pop();
    s
}

/// id трека → адрес pulseya:// (ошибки — без токена и без ссылок)
pub fn resolve(id: &str, token: &str, q: &str) -> Result<String, String> {
    let token = token.trim();
    if token.is_empty() { return Err("нет токена".into()); }
    let track = id.split(':').next().unwrap_or("").trim();
    if track.is_empty() || !track.chars().all(|c| c.is_ascii_digit()) { return Err("не трек Яндекса".into()); }
    let q = match q { "lq" | "nq" | "lossless" => q, _ => "lossless" };
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut u = reqwest::Url::parse("https://api.music.yandex.net/get-file-info").map_err(|e| e.to_string())?;
    u.query_pairs_mut()
        .append_pair("ts", &ts.to_string()).append_pair("trackId", track).append_pair("quality", q)
        .append_pair("codecs", CODECS).append_pair("transports", "encraw").append_pair("sign", &sign(ts, track, q));
    let auth = format!("OAuth {token}");
    let body = tauri::async_runtime::block_on(async move {
        let r = reqwest::Client::new().get(u)
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621").header("Accept-Language", "ru")
            .header("User-Agent", "Yandex-Music-API").header("Authorization", auth)
            .timeout(std::time::Duration::from_secs(15)).send().await.map_err(|e| e.without_url().to_string())?;
        let st = r.status().as_u16();
        let t = r.text().await.map_err(|e| e.without_url().to_string())?;
        if st != 200 { return Err(format!("Яндекс ответил {st}")); }
        Ok::<String, String>(t)
    })?;
    let d: serde_json::Value = serde_json::from_str(&body).map_err(|_| "ответ не JSON".to_string())?;
    let di = &d["result"]["downloadInfo"];
    let mut urls: Vec<String> = di["urls"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    if urls.is_empty() { if let Some(x) = di["url"].as_str() { urls.push(x.to_string()); } }
    if urls.is_empty() { return Err("нет ссылки".into()); }
    let key = di["key"].as_str().map(String::from);
    let codec = di["codec"].as_str().unwrap_or("").to_lowercase();
    crate::yastream::add(urls, key, Some(codec))
}

/// трек Яндекса → тот же вид, что даёт yandex.js track() (окно вставит его в свою очередь как есть)
pub fn track_json(t: &serde_json::Value) -> Option<serde_json::Value> {
    use serde_json::json;
    if t["available"] == json!(false) { return None; }
    let title = t["title"].as_str()?;
    if title.is_empty() { return None; }
    let id = match &t["id"] { serde_json::Value::String(s) => s.clone(), serde_json::Value::Number(n) => n.to_string(), _ => return None };
    let al = &t["albums"][0];
    let cov = |u: &serde_json::Value, s: &str| u.as_str().filter(|x| !x.is_empty()).map(|x| format!("https://{}", x.replacen("%%", s, 1))).unwrap_or_default();
    let cu = if t["coverUri"].is_string() { &t["coverUri"] } else { &al["coverUri"] };
    let artists: Vec<serde_json::Value> = t["artists"].as_array().map(|a| a.iter().map(|x| json!({ "id": match &x["id"] { serde_json::Value::Number(n) => n.to_string(), v => v.as_str().unwrap_or("").to_string() }, "name": x["name"] })).collect()).unwrap_or_default();
    let artist = artists.iter().filter_map(|a| a["name"].as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
    let ver = t["version"].as_str().filter(|v| !v.is_empty()).map(|v| format!(" ({v})")).unwrap_or_default();
    let li = &t["lyricsInfo"];
    let lyrics = if li.is_object() { json!(if li["hasAvailableSyncLyrics"] == json!(true) { 2 } else if li["hasAvailableTextLyrics"] == json!(true) { 1 } else { 0 }) } else { serde_json::Value::Null };
    Some(json!({
        "id": id, "title": format!("{title}{ver}"), "artist": artist, "artists": artists,
        "album": if al.is_object() { json!({ "id": match &al["id"] { serde_json::Value::Number(n) => n.to_string(), v => v.as_str().unwrap_or("").to_string() }, "title": al["title"], "year": al["year"] }) } else { serde_json::Value::Null },
        "cover": cov(cu, "400x400"), "coverBig": cov(cu, "1000x1000"),
        "dur": ((t["durationMs"].as_f64().unwrap_or(0.0)) / 1000.0).round() as i64,
        "explicit": t["contentWarning"] == json!("explicit"),
        "genre": al["genre"].as_str().unwrap_or(""),
        "lyrics": lyrics,
    }))
}

/// 21.12 очередь движка в фоне: треки станции Яндекса (user:onyourwave — «Моя волна», track:<id> — похожее на трек)
/// после трека after. Ссылок на звук здесь нет — движок возьмёт их, когда дойдёт (resolve)
pub fn station(st: &str, after: &str, token: &str) -> Result<Vec<serde_json::Value>, String> {
    let token = token.trim();
    if token.is_empty() { return Err("нет токена".into()); }
    let ok = st == "user:onyourwave" || (st.starts_with("track:") && st[6..].chars().all(|c| c.is_ascii_digit()) && st.len() > 6);
    if !ok { return Err("неизвестная станция".into()); }
    let mut u = reqwest::Url::parse(&format!("https://api.music.yandex.net/rotor/station/{st}/tracks")).map_err(|e| e.to_string())?;
    { let mut q = u.query_pairs_mut(); q.append_pair("settings2", "true"); if after.chars().all(|c| c.is_ascii_digit()) && !after.is_empty() { q.append_pair("queue", after); } }
    let auth = format!("OAuth {token}");
    let body = tauri::async_runtime::block_on(async move {
        let r = reqwest::Client::new().get(u)
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621").header("Accept-Language", "ru")
            .header("User-Agent", "Yandex-Music-API").header("Authorization", auth)
            .timeout(std::time::Duration::from_secs(15)).send().await.map_err(|e| e.without_url().to_string())?;
        let st = r.status().as_u16();
        let t = r.text().await.map_err(|e| e.without_url().to_string())?;
        if st != 200 { return Err(format!("Яндекс ответил {st}")); }
        Ok::<String, String>(t)
    })?;
    let d: serde_json::Value = serde_json::from_str(&body).map_err(|_| "ответ не JSON".to_string())?;
    Ok(d["result"]["sequence"].as_array().map(|a| a.iter().filter_map(|x| track_json(&x["track"])).collect()).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hmac_and_base64() {
        // RFC 4231 / известный пример: HMAC-SHA256("key", "The quick brown fox jumps over the lazy dog")
        let h = hmac_sha256(b"key", b"The quick brown fox jumps over the lazy dog");
        let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8");
        assert_eq!(b64(b""), ""); assert_eq!(b64(b"f"), "Zg=="); assert_eq!(b64(b"fo"), "Zm8="); assert_eq!(b64(b"foo"), "Zm9v"); assert_eq!(b64(b"foobar"), "Zm9vYmFy");
        let s = sign(1700000000, "12345", "lossless");
        assert_eq!(s.len(), 43, "base64 от 32 байт без последнего «=»");
        assert!(!s.ends_with('='));
    }
    #[test]
    fn track_like_yandex_js() {
        let t = serde_json::json!({ "id": 123, "title": "Песня", "version": "Live", "durationMs": 201500, "contentWarning": "explicit",
            "artists": [{ "id": 5, "name": "А" }, { "id": 6, "name": "Б" }], "albums": [{ "id": 7, "title": "Альбом", "year": 2020, "genre": "rap", "coverUri": "avatars.yandex.net/get-music-content/x/%%" }],
            "lyricsInfo": { "hasAvailableSyncLyrics": false, "hasAvailableTextLyrics": true } });
        let j = track_json(&t).unwrap();
        assert_eq!(j["id"], "123"); assert_eq!(j["title"], "Песня (Live)"); assert_eq!(j["artist"], "А, Б");
        assert_eq!(j["album"]["id"], "7"); assert_eq!(j["dur"], 202); assert_eq!(j["explicit"], true); assert_eq!(j["lyrics"], 1);
        assert_eq!(j["cover"], "https://avatars.yandex.net/get-music-content/x/400x400");
        assert!(track_json(&serde_json::json!({ "id": 1, "title": "x", "available": false })).is_none());
        assert!(station("user:onyourwave", "", "").is_err());
        assert!(station("evil/../x", "", "t").is_err());
    }
    #[test]
    fn resolve_needs_token_and_track() {
        assert!(resolve("123", "", "lossless").is_err());
        assert!(resolve("loc:abc", "t", "lossless").is_err());
    }
}
