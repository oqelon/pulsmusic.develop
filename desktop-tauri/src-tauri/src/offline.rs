// 25.12 Песни без интернета. Скачанное лежит в папке программы и играет через тот же адрес pulseya://s/<id>, что и из сети:
// Два вида: скачанное человеком (pin) — не удаляется никогда; кеш прослушанного — сохраняется сам, при нехватке места уходит самое давнее.
// движок, перемотка и переход к следующему треку работают как обычно. Файлы зашифрованы ключом этой установки — это запас
// для Пульса, а не файлы для копирования. Удалили программу — удалилось и скачанное.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const PRE: &str = "off-";
const STEP: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item { pub size: u64, pub mime: String, #[serde(default)] pub codec: String, #[serde(default)] pub sr: u32, #[serde(default)] pub bits: u32,
    /// скачал сам человек; false — кеш прослушанного
    #[serde(default)] pub pin: bool,
    /// когда играла последний раз (секунды) и в каком качестве сохранена
    #[serde(default)] pub used: u64, #[serde(default)] pub q: String }

fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }
/// что убрать, чтобы кеш прослушанного уложился в limit: самое давнее; скачанное человеком и песню keep не трогаем
fn extra(items: &HashMap<String, Item>, limit: u64, keep: &str) -> Vec<String> {
    let mut sum: u64 = items.values().filter(|i| !i.pin).map(|i| i.size).sum(); let mut v: Vec<_> = items.iter().filter(|(k, i)| !i.pin && k.as_str() != keep).collect(); v.sort_by_key(|(k, i)| (i.used, k.to_string()));
    let mut out = vec![]; for (k, i) in v { if sum <= limit { break; } sum -= i.size; out.push(k.clone()); } out
}

struct St { dir: PathBuf, key: Vec<u8>, items: HashMap<String, Item>, metas: HashMap<String, serde_json::Value>, cfg: Cfg }
#[derive(Serialize, Deserialize, Clone)]
struct Cfg { limit: u64, q: String }
impl Default for Cfg { fn default() -> Self { Cfg { limit: 2 << 30, q: String::new() } } }
fn rank(q: &str) -> u8 { match q { "lq" => 1, "nq" => 2, _ => 3 } }
fn st() -> &'static Mutex<Option<St>> { static S: OnceLock<Mutex<Option<St>>> = OnceLock::new(); S.get_or_init(|| Mutex::new(None)) }
static STOP: AtomicU64 = AtomicU64::new(0);

/// номер трека: только цифры («123:456» — трек и альбом — берём трек)
fn clean(id: &str) -> Option<String> { let s = id.trim_start_matches(PRE).split(':').next().unwrap_or(""); (!s.is_empty() && s.len() < 20 && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.to_string()) }
fn song(dir: &Path, id: &str) -> PathBuf { dir.join(format!("{id}.pls")) }
fn pic(dir: &Path, id: &str) -> PathBuf { dir.join(format!("{id}.jpg")) }
fn key_of(k: &[u8], id: &str) -> Vec<u8> { crate::yaresolve::hmac_sha256(k, id.as_bytes()).to_vec() }

pub fn init(dir: PathBuf) -> Result<(), String> {
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let kp = dir.join("key");
    let key = match std::fs::read(&kp) { Ok(k) if k.len() == 32 => k, _ => { let mut k = vec![0u8; 32]; getrandom::getrandom(&mut k).map_err(|e| e.to_string())?; std::fs::write(&kp, &k).map_err(|e| e.to_string())?; k } };
    let mut items: HashMap<String, Item> = std::fs::read(dir.join("index.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    // запись есть, а файла нет или он короче — такой песни у нас нет
    items.retain(|id, it| std::fs::metadata(song(&dir, id)).map(|m| m.len() == it.size).unwrap_or(false));
    let mut metas: HashMap<String, serde_json::Value> = std::fs::read(dir.join("meta.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(); metas.retain(|k, _| items.contains_key(k));
    let cfg = std::fs::read(dir.join("cfg.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    // недокачанное с прошлого раза и файлы без записи
    if let Ok(rd) = std::fs::read_dir(&dir) { for f in rd.flatten() { let n = f.file_name().to_string_lossy().to_string(); let own = n.split('.').next().unwrap_or("").to_string();
        if n.ends_with(".part") || ((n.ends_with(".pls") || n.ends_with(".jpg")) && !items.contains_key(&own)) { let _ = std::fs::remove_file(f.path()); } } }
    for id in items.keys() { let p = pic(&dir, id); if p.exists() { crate::localfile::register_cover(&format!("{PRE}{id}"), p); } }
    *st().lock().map_err(|_| "замок")? = Some(St { dir, key, items, metas, cfg });
    Ok(())
}
fn write_index(s: &St) -> Result<(), String> {
    let t = s.dir.join("index.tmp"); std::fs::write(&t, serde_json::to_vec(&s.items).map_err(|e| e.to_string())?).map_err(io_err)?; std::fs::rename(&t, s.dir.join("index.json")).map_err(io_err)
}
fn write_metas(s: &St) { let t = s.dir.join("meta.tmp"); if let Ok(b) = serde_json::to_vec(&s.metas) { if std::fs::write(&t, b).is_ok() { let _ = std::fs::rename(&t, s.dir.join("meta.json")); } } }
fn io_err(e: std::io::Error) -> String { if e.raw_os_error() == Some(28) || e.raw_os_error() == Some(112) { "место на устройстве закончилось".into() } else { format!("не записалось: {e}") } }

pub fn has(id: &str) -> bool { get(id).is_some() }
fn get(id: &str) -> Option<(PathBuf, Vec<u8>, Item)> { let id = clean(id)?; let g = st().lock().ok()?; let s = g.as_ref()?; let it = s.items.get(&id)?; Some((song(&s.dir, &id), key_of(&s.key, &id), it.clone())) }
pub fn mime(id: &str) -> Option<&'static str> { let m = get(id)?.2.mime; Some(match m.as_str() { "audio/flac" => "audio/flac", "audio/mp4" => "audio/mp4", _ => "audio/mpeg" }) }
pub fn fmt(id: &str) -> Option<crate::yastream::Fmt> {
    let it = get(id)?.2; if it.sr == 0 { return None; }
    let codec = ["FLAC", "ALAC", "HE-AAC", "AAC", "MP3", "flac", "alac", "aac", "mp3"].into_iter().find(|c| *c == it.codec)?;
    Some(crate::yastream::Fmt { codec, sr: it.sr, bits: it.bits })
}
/// байты [a, b] песни → (длина, данные)
pub fn read(id: &str, a: u64, b: u64) -> Result<(u64, Vec<u8>), String> {
    let (p, key, it) = get(id).ok_or("песни нет среди скачанных")?; read_file(&p, &key, it.size, a, b)
}
fn read_file(p: &Path, key: &[u8], size: u64, a: u64, b: u64) -> Result<(u64, Vec<u8>), String> {
    if size == 0 || a >= size { return Ok((size, vec![])); }
    let b = b.min(size - 1); let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?; f.seek(SeekFrom::Start(a)).map_err(|e| e.to_string())?;
    let mut v = vec![0u8; (b - a + 1) as usize]; f.read_exact(&mut v).map_err(|e| e.to_string())?;
    crate::yastream::decrypt_at(key, a, &mut v)?; Ok((size, v))
}

/// всё, что есть: { номер: { size, pin, used, q, …, meta: { title, artist, cover, … } } }
pub fn list() -> serde_json::Value {
    let Ok(g) = st().lock() else { return serde_json::json!({}) }; let Some(s) = g.as_ref() else { return serde_json::json!({}) };
    s.items.iter().map(|(k, i)| { let mut v = serde_json::to_value(i).unwrap_or_default(); v["meta"] = s.metas.get(k).cloned().unwrap_or_default(); v["art"] = pic(&s.dir, k).exists().into(); (k.clone(), v) }).collect::<serde_json::Map<_, _>>().into()
}
/// настройки кеша: сколько места ему можно (0 — выключен) и качество звука из настроек
pub fn cfg(limit: u64, q: String) -> Result<Vec<String>, String> { { let mut g = st().lock().map_err(|_| "замок")?; let s = g.as_mut().ok_or("хранилище не открыто")?; s.cfg = Cfg { limit, q }; let _ = std::fs::write(s.dir.join("cfg.json"), serde_json::to_vec(&s.cfg).unwrap_or_default()); } trim(limit, "") }
/// движок: песня играет больше 15 секунд. Есть у нас — отмечаем, что свежая; нет — сохраняем в кеш (она уже загружена для игры, второй раз из сети не берётся)
pub fn played(app: &tauri::AppHandle, id: &str, src: &str, meta: serde_json::Value) {
    let Some(id) = clean(id) else { return }; let sid = src.rsplit('/').next().unwrap_or("").to_string();
    let Some(c) = st().lock().ok().and_then(|g| g.as_ref().map(|s| s.cfg.clone())) else { return };
    if let Some((_, _, it)) = get(&id) { touch(&id); if sid.starts_with(PRE) || it.pin || rank(&it.q) >= rank(&c.q) { return; } }
    if c.limit == 0 || sid.is_empty() || sid.starts_with(PRE) || !src.contains("pulseya") { return; }
    let app = app.clone(); let cover = meta["cover"].as_str().filter(|s| s.starts_with("https://")).map(|s| s.to_string());
    tauri::async_runtime::spawn(async move {
        match save(&id, &sid, cover, false, c.q.clone(), meta, |_| {}).await { Ok(_) => { let _ = trim(c.limit, &id); let _ = tauri::Emitter::emit(&app, "pulse-offline-list", ()); } Err(e) => eprintln!("[offline] кеш {id}: {e}") }
    });
}
pub fn stop() { STOP.fetch_add(1, Ordering::SeqCst); }
/// песня снова играет — она свежая
pub fn touch(id: &str) { let Some(id) = clean(id) else { return }; if let Ok(mut g) = st().lock() { if let Some(s) = g.as_mut() { if let Some(i) = s.items.get_mut(&id) { i.used = now(); let _ = write_index(s); } } } }
/// скачать навсегда то, что уже в кеше (или наоборот — вернуть в кеш): без новой загрузки
pub fn pin(ids: &[String], on: bool) -> Result<(), String> { let mut g = st().lock().map_err(|_| "замок")?; let s = g.as_mut().ok_or("хранилище не открыто")?; for id in ids.iter().filter_map(|i| clean(i)) { if let Some(i) = s.items.get_mut(&id) { i.pin = on; } } write_index(s) }
/// уложить кеш прослушанного в limit байт; вернуть, что убрано
pub fn trim(limit: u64, keep: &str) -> Result<Vec<String>, String> { let v = { let g = st().lock().map_err(|_| "замок")?; extra(&g.as_ref().ok_or("хранилище не открыто")?.items, limit, &clean(keep).unwrap_or_default()) }; if !v.is_empty() { del(&v)?; } Ok(v) }
pub fn del(ids: &[String]) -> Result<(), String> {
    let mut g = st().lock().map_err(|_| "замок")?; let s = g.as_mut().ok_or("хранилище не открыто")?;
    for id in ids.iter().filter_map(|i| clean(i)) { s.items.remove(&id); s.metas.remove(&id); let _ = std::fs::remove_file(song(&s.dir, &id)); let _ = std::fs::remove_file(pic(&s.dir, &id)); }
    write_metas(s); write_index(s)
}
/// скачать: src — адрес pulseya://s/… (его уже зарегистрировал обычный запрос песни), tell — доля готового
pub async fn save(id: &str, src: &str, cover: Option<String>, pin: bool, q: String, meta: serde_json::Value, tell: impl Fn(f64)) -> Result<Item, String> {
    let id = clean(id).ok_or("не тот номер трека")?; let sid = src.rsplit('/').next().unwrap_or("").to_string();
    let (dir, key) = { let g = st().lock().map_err(|_| "замок")?; let s = g.as_ref().ok_or("хранилище не открыто")?; (s.dir.clone(), key_of(&s.key, &id)) };
    let my = STOP.load(Ordering::SeqCst); let part = dir.join(format!("{id}.{}.part", if pin { "p" } else { "c" }));   // кеш и скачивание одной песни разом друг другу не мешают
    let r: Result<u64, String> = async {
        let mut f = std::fs::File::create(&part).map_err(io_err)?; let (mut pos, mut total) = (0u64, 0u64);
        loop {
            if pin && STOP.load(Ordering::SeqCst) != my { return Err("остановлено".into()); }
            let mut got = Err(String::new());
            for k in 0..3u64 { got = crate::yastream::read_range(&sid, pos, pos + STEP - 1).await; if got.is_ok() { break; } let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(std::time::Duration::from_millis(400 * (k + 1)))).await; }
            let (t, mut d) = got?;
            if total == 0 { total = t; if total < 10_000 { return Err("пустой файл".into()); } } else if t != total { return Err("файл поменялся во время загрузки".into()); }
            if d.is_empty() { return Err("загрузка оборвалась".into()); }
            crate::yastream::decrypt_at(&key, pos, &mut d)?; f.write_all(&d).map_err(io_err)?; pos += d.len() as u64; tell(pos as f64 / total as f64);
            if pos >= total { break; }
        }
        f.sync_all().map_err(io_err)?; Ok(total)
    }.await;
    let size = match r { Ok(n) => n, Err(e) => { let _ = std::fs::remove_file(&part); return Err(e); } };
    let fm = crate::yastream::fmt_of(&format!("pulseya://s/{sid}"));
    let it = Item { size, mime: crate::yastream::mime_of_id(&sid).unwrap_or("audio/mpeg").into(), codec: fm.map(|f| f.codec.to_string()).unwrap_or_default(), sr: fm.map(|f| f.sr).unwrap_or(0), bits: fm.map(|f| f.bits).unwrap_or(0), pin, used: now(), q };
    if let Some(u) = cover { if let Ok(b) = crate::yastream::small_get(&u, 3 * 1024 * 1024).await { if std::fs::write(pic(&dir, &id), &b).is_ok() { crate::localfile::register_cover(&format!("{PRE}{id}"), pic(&dir, &id)); } } }
    std::fs::rename(&part, song(&dir, &id)).map_err(io_err)?;
    let mut g = st().lock().map_err(|_| "замок")?; let s = g.as_mut().ok_or("хранилище не открыто")?; let it = Item { pin: pin || s.items.get(&id).map(|o| o.pin).unwrap_or(false), ..it }; if meta.is_object() { s.metas.insert(id.clone(), meta); write_metas(s); } s.items.insert(id, it.clone()); write_index(s)?; Ok(it)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("pulse-off-{}", std::process::id())); let _ = std::fs::remove_dir_all(&dir);
        init(dir.clone()).unwrap(); assert!(!has("123"));
        let src: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        { let mut g = st().lock().unwrap(); let s = g.as_mut().unwrap(); let mut d = src.clone(); crate::yastream::decrypt_at(&key_of(&s.key, "123"), 0, &mut d).unwrap(); assert_ne!(d, src, "на диске — не сам звук"); std::fs::write(song(&s.dir, "123"), &d).unwrap();
          s.items.insert("123".into(), Item { size: d.len() as u64, mime: "audio/flac".into(), codec: String::new(), sr: 0, bits: 0, pin: true, used: 5, q: "nq".into() }); write_index(s).unwrap(); }
        for (a, b) in [(0u64, 99u64), (17, 5000), (299_990, 400_000), (131_071, 131_100)] { let (t, v) = read("off-123:9", a, b).unwrap(); assert_eq!(t, 300_000); assert_eq!(v, src[a as usize..(b as usize + 1).min(300_000)]); }
        assert_eq!(read("123", 300_000, 300_010).unwrap().1.len(), 0); assert_eq!(mime("123"), Some("audio/flac"));
        // открыли заново: песня на месте; недокачанное и чужое убрано; пропал файл — пропала и запись
        std::fs::write(dir.join("55.part"), b"x").unwrap(); std::fs::write(dir.join("77.pls"), b"x").unwrap(); init(dir.clone()).unwrap(); assert!(has("123")); assert!(!dir.join("55.part").exists() && !dir.join("77.pls").exists());
        std::fs::write(song(&dir, "123"), b"short").unwrap(); init(dir.clone()).unwrap(); assert!(!has("123"));
        for bad in ["../x", "loc:1", "", "12a"] { assert!(clean(bad).is_none(), "{bad}"); }
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn cache_drops_oldest_but_never_downloads() {
        let it = |size, pin, used| Item { size, mime: String::new(), codec: String::new(), sr: 0, bits: 0, pin, used, q: String::new() };
        let m: HashMap<String, Item> = [("1".into(), it(100, false, 10)), ("2".into(), it(100, false, 5)), ("3".into(), it(900, true, 1)), ("4".into(), it(100, false, 20))].into();
        assert_eq!(extra(&m, 300, ""), Vec::<String>::new()); assert_eq!(extra(&m, 200, ""), vec!["2"]); assert_eq!(extra(&m, 100, ""), vec!["2", "1"]);
        assert_eq!(extra(&m, 200, "2"), vec!["1"], "играющую не трогаем"); assert_eq!(extra(&m, 0, ""), vec!["2", "1", "4"], "скачанное остаётся");
        // старая запись без новых полей читается
        let o: Item = serde_json::from_str(r#"{"size":1,"mime":"audio/flac"}"#).unwrap(); assert!(!o.pin && o.used == 0);
    }
}
