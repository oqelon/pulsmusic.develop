//! 23.12 «Живая» тестовая сборка для компьютера: правки интерфейса приходят сами, без установки.
//! Только в тестовых сборках (RELEASE = false): в выпуске ни одна функция отсюда ничего не делает.
//!
//! Разработчик кладёт в ветку live-test два файла: live.json { payload, sig } и ui.pak (формат — ota.rs). Программа раз в 15 с
//! спрашивает у GitHub номер последнего коммита этой ветки; сменился — берёт файлы ровно этого коммита. Подпись Ed25519 стоит на
//! payload со своей приставкой («PULSE-LIVE-V1\n»): пакет отсюда не подойдёт выпущенной программе, а чужой — этой. В payload: seq
//! (растёт), номера сборок, которым пакет подходит, размер и SHA-256 пакета.
//!
//! Меняется только веб-часть. Когда перейти — решает само окно (services/live.js): не во время записи CD и не под рукой. Звук играет
//! движок, поэтому при перезагрузке страницы он не прерывается. Новый интерфейс не ответил за 25 с — возвращается прежний.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::ota::{hex, open_pak, Files};
use crate::RELEASE;

const REFS: &str = "https://github.com/oqelon/pulsmusic.develop.git/info/refs?service=git-upload-pack";
const RAW: [&str; 2] = ["https://raw.githubusercontent.com/oqelon/pulsmusic.develop/", "https://cdn.jsdelivr.net/gh/oqelon/pulsmusic.develop@"];
const BRANCH: &str = "refs/heads/live-test";
const MAX: u64 = 64 << 20;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Info { pub channel: String, pub seq: u64, pub builds: Vec<u64>, pub sha256: String, pub size: u64, pub note: String }

pub fn parse(raw: &[u8], key: &str) -> Result<Info, String> {
    let j: Value = serde_json::from_slice(raw).map_err(|_| "описание правки повреждено")?;
    let (p, s) = (j["payload"].as_str().unwrap_or(""), j["sig"].as_str().unwrap_or(""));
    if p.is_empty() || !crate::updater::good(&format!("PULSE-LIVE-V1\n{p}"), s, key) { return Err("подпись правки не сошлась".into()); }
    let i: Info = serde_json::from_str(p).map_err(|_| "описание правки не читается")?;
    if i.channel != "live-desktop" || i.sha256.len() != 64 || i.size == 0 || i.size > MAX { return Err("описание правки не подходит".into()); }
    Ok(i)
}
/// номер последнего коммита ветки из ответа git (info/refs)
pub fn head(body: &str) -> Option<String> {
    body.lines().find_map(|l| { let l = l.trim_end_matches('\0').trim(); let (a, name) = l.rsplit_once(' ')?; if name != BRANCH || a.len() < 40 { return None; } let h = &a[a.len() - 40..]; h.bytes().all(|c| c.is_ascii_hexdigit()).then(|| h.to_string()) })
}
/// поменялись только стили — страницу перезагружать не нужно
fn only_css(a: &dyn Fn(&str) -> Option<Vec<u8>>, new: &Files) -> bool {
    let mut css = false;
    for (k, v) in new { if let Some(v) = v { if a(k).as_deref() != Some(&v[..]) { match k.as_str() { "/app.css" => css = true, "/index.html" => {} _ => return false } } } }
    css
}

struct Ready { info: Info, files: Arc<Files>, raw: Vec<u8>, json: Vec<u8> }
struct St { seq: u64, dir: PathBuf, next: Option<Ready>, prev: Option<(u64, Option<Arc<Files>>)>, bad: Vec<String>, trial: bool }
static ST: Mutex<Option<St>> = Mutex::new(None);
static ACTIVE: RwLock<Option<Arc<Files>>> = RwLock::new(None);
fn with<T>(f: impl FnOnce(&mut St) -> T) -> Option<T> { ST.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(f) }

mod app {
    use super::*;
    use std::borrow::Cow;
    use std::sync::OnceLock;
    use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
    use tauri::{Assets, Manager, Wry};

    static EMB: OnceLock<Box<dyn Assets<Wry>>> = OnceLock::new();
    struct Layer;
    impl Assets<Wry> for Layer {
        fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
            let a = ACTIVE.read().ok().and_then(|g| g.clone());
            if let Some(Some(b)) = a.as_ref().and_then(|m| m.get(key.as_ref())) { return Some(Cow::Owned(b.to_vec())); }
            EMB.get()?.get(key)
        }
        fn iter(&self) -> Box<AssetsIter<'_>> { match EMB.get() { Some(e) => e.iter(), None => Box::new(std::iter::empty()) } }
        fn csp_hashes(&self, p: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> { match EMB.get() { Some(e) => e.csp_hashes(p), None => Box::new(std::iter::empty()) } }
    }
    fn emb(k: &str) -> Option<Vec<u8>> { EMB.get()?.get(&AssetKey::from(k)).map(|x| x.into_owned()) }
    fn now(k: &str) -> Option<Vec<u8>> { let a = ACTIVE.read().ok().and_then(|g| g.clone()); match a.as_ref().and_then(|m| m.get(k)) { Some(Some(b)) => Some(b.to_vec()), _ => emb(k) } }

    pub fn layer(ctx: &mut tauri::Context<Wry>) { if RELEASE { return; } let e = ctx.set_assets(Box::new(Layer)); let _ = EMB.set(e); }
    fn check(json: &[u8], raw: &[u8]) -> Result<(Info, Arc<Files>), String> {
        let i = parse(json, crate::updater::KEY)?;
        if !i.builds.contains(&crate::updater::build_no()) { return Err("правка для другой сборки".into()); }
        Ok((i.clone(), Arc::new(open_pak(raw, &i.sha256, &format!("live-{}", i.seq), &emb)?)))
    }
    /// при запуске: последняя полученная правка — сразу; дальше следим за новыми
    pub fn start(app: &tauri::AppHandle) {
        if RELEASE { return; }
        let Ok(d) = app.path().app_data_dir().map(|d| d.join("live")) else { return };
        let mut seq = 0;
        if let (Ok(j), Ok(r)) = (std::fs::read(d.join("live.json")), std::fs::read(d.join("ui.pak"))) { if let Ok((i, f)) = check(&j, &r) { seq = i.seq; if let Ok(mut a) = ACTIVE.write() { *a = Some(f); } } }
        *ST.lock().unwrap_or_else(|e| e.into_inner()) = Some(St { seq, dir: d, next: None, prev: None, bad: Vec::new(), trial: false });
        let h = app.clone();
        tauri::async_runtime::spawn(async move {
            let Ok(c) = reqwest::Client::builder().user_agent("git/2.45 (Pulse live test)").connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(90)).build() else { return };
            let mut seen = String::new();
            loop {
                if let Ok(Some(s)) = poll(&c, &seen).await { match take(&c, &s).await { Ok(new) => { seen = s; if new { offer(&h); } } Err(e) => eprintln!("[live] {e}") } }
                let _ = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(Duration::from_secs(15))).await;
            }
        });
    }
    async fn get(c: &reqwest::Client, u: &str) -> Result<Vec<u8>, String> {
        let r = c.get(u).send().await.map_err(|e| e.to_string())?; if !r.status().is_success() { return Err(format!("ответ {}", r.status().as_u16())); }
        if r.content_length().unwrap_or(0) > MAX { return Err("слишком большой файл".into()); }
        Ok(r.bytes().await.map_err(|e| e.to_string())?.to_vec())
    }
    async fn poll(c: &reqwest::Client, seen: &str) -> Result<Option<String>, String> { let b = get(c, REFS).await?; Ok(head(&String::from_utf8_lossy(&b)).filter(|h| h != seen)) }
    async fn file(c: &reqwest::Client, sha: &str, n: &str) -> Result<Vec<u8>, String> { let mut e = String::new(); for r in RAW { match get(c, &format!("{r}{sha}/{n}")).await { Ok(b) => return Ok(b), Err(x) => e = x } } Err(e) }
    /// Ok(true) — есть новая проверенная правка
    async fn take(c: &reqwest::Client, sha: &str) -> Result<bool, String> {
        let j = file(c, sha, "live.json").await?; let i = parse(&j, crate::updater::KEY)?;
        let fresh = with(|s| i.seq > s.seq && s.next.as_ref().map_or(true, |n| i.seq > n.info.seq) && !s.bad.contains(&i.sha256)).unwrap_or(false);
        if !fresh || !i.builds.contains(&crate::updater::build_no()) { return Ok(false); }
        let raw = file(c, sha, "ui.pak").await?;
        let r = tauri::async_runtime::spawn_blocking(move || check(&j, &raw).map(|(info, files)| Ready { info, files, raw, json: j })).await.map_err(|e| e.to_string())?;
        // пакет не прошёл проверку — второй раз тот же не берём
        match r { Ok(r) => { with(|s| s.next = Some(r)); Ok(true) } Err(e) => { with(|s| s.bad.push(i.sha256)); eprintln!("[live] {e}"); Ok(false) } }
    }
    /// сказать окну, что есть правка. Окно не понимает (интерфейс сломан прошлой правкой) — переключаем сами
    fn offer(app: &tauri::AppHandle) {
        let Some((seq, note, css)) = with(|s| s.next.as_ref().map(|n| (n.info.seq, n.info.note.clone(), only_css(&now, &n.files)))).flatten() else { return };
        let Some(w) = app.get_webview_window("main") else { let _ = go(app, false); return };
        let _ = w.eval(format!("window.__pulseLive&&window.__pulseLive({})", json!({ "seq": seq, "note": note, "css": css })));
        let h = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(6));
            if with(|s| s.next.as_ref().map_or(false, |n| n.info.seq == seq) && !SEEN.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(false) { let _ = go(&h, true); }
        });
    }
    static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    /// окно получило предложение и само выберет время
    pub fn seen() { SEEN.store(true, std::sync::atomic::Ordering::SeqCst); }
    /// переключиться на полученную правку
    pub fn go(app: &tauri::AppHandle, reload: bool) -> Value {
        SEEN.store(false, std::sync::atomic::Ordering::SeqCst);
        let r = with(|s| { let n = s.next.take()?;
            let was = ACTIVE.read().ok().and_then(|g| g.clone()); s.prev = Some((s.seq, was)); s.seq = n.info.seq; s.trial = true;
            if let Ok(mut a) = ACTIVE.write() { *a = Some(n.files.clone()); }
            let _ = std::fs::create_dir_all(&s.dir); let ok = std::fs::write(s.dir.join("ui.pak"), &n.raw).and_then(|_| std::fs::write(s.dir.join("live.json"), &n.json)); if let Err(e) = ok { eprintln!("[live] не сохранилось: {e}"); }
            Some((n.info.seq, n.info.sha256)) }).flatten();
        let Some((seq, sha)) = r else { return Value::Null };
        if reload { if let Some(w) = app.get_webview_window("main") { let _ = w.eval("location.reload()"); } }
        let h = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(25));
            let back = with(|s| { if !s.trial || s.seq != seq { return false; } s.trial = false; s.bad.push(sha); let _ = std::fs::remove_file(s.dir.join("live.json"));
                if let Some((q, f)) = s.prev.take() { s.seq = q; if let Ok(mut a) = ACTIVE.write() { *a = f; } } true }).unwrap_or(false);
            if back { eprintln!("[live] правка {seq} не открылась — вернул прежний интерфейс"); if let Some(w) = h.get_webview_window("main") { let _ = w.eval("location.reload()"); } }
        });
        json!({ "seq": seq })
    }
    /// интерфейс открылся и работает
    pub fn ok() -> Value { if RELEASE { return Value::Null; } with(|s| { s.trial = false; s.prev = None; json!({ "seq": s.seq, "build": crate::updater::build_no() }) }).unwrap_or(Value::Null) }
}
pub use app::*;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_branch() {
        let h = "a".repeat(40); let o = "b".repeat(40);
        let b = format!("001e# service=git-upload-pack\n0000015a{o} HEAD\0multi_ack symref=HEAD:refs/heads/main\n003f{o} refs/heads/live-test-old\n0042{h} refs/heads/live-test\n003d{o} refs/heads/main\n0000");
        assert_eq!(head(&b), Some(h)); assert_eq!(head("0000"), None);
    }
    #[test]
    fn foreign_feed_is_refused() {
        assert!(parse(b"{\"payload\":\"{}\",\"sig\":\"AAAA\"}", crate::updater::KEY).is_err());
        assert!(parse(b"nope", crate::updater::KEY).is_err());
    }
    #[test]
    fn style_only_change() {
        let now = |k: &str| match k { "/app.css" => Some(b"a".to_vec()), "/app.js" => Some(b"js".to_vec()), _ => None };
        let mk = |css: &str, js: &str| -> Files { [("/app.css", css), ("/app.js", js), ("/index.html", "x")].iter().map(|(k, v)| (k.to_string(), Some(Arc::from(v.as_bytes())))).chain([("/a.webp".to_string(), None)]).collect() };
        assert!(only_css(&now, &mk("b", "js"))); assert!(!only_css(&now, &mk("b", "js2"))); assert!(!only_css(&now, &mk("a", "js")));
    }
    /// настоящий пакет, подписанный ключом разработчика (tools/live.py кладёт образец)
    #[test]
    fn real_sample_opens() {
        let (Ok(j), Ok(r)) = (std::fs::read("tests/live/live.json"), std::fs::read("tests/live/ui.pak")) else { return };
        let i = parse(&j, crate::updater::KEY).unwrap(); let f = open_pak(&r, &i.sha256, &format!("live-{}", i.seq), &|_| None).unwrap();
        assert!(f.contains_key("/app.js")); assert_eq!(hex(&Sha256::digest(&r)), i.sha256);
    }
}
