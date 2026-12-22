//! 22.12 Обновление интерфейса Android «по воздуху» — без APK и установщика.
//!
//! Что так обновляется: только веб-часть (index.html, app.js, app.css, картинки, реплики DJ) — то, что окно и так берёт
//! из ресурсов программы. Kotlin, Rust, библиотеки, разрешения — никогда: это APK (updater.rs, android.json).
//!
//! Как устроено. Окно открывает http://tauri.localhost/index.html, файлы отдаёт `Layer`: есть проверенный пакет — из него,
//! нет — встроенные в APK. Адрес страницы не меняется, поэтому вход, настройки, плейлисты (localStorage) остаются на месте.
//!
//! Лента — updates/ota/android.json ветки main (плюс jsDelivr): { payload: "<json строкой>", sig }. Подпись Ed25519 стоит на
//! всём payload («PULSE-OTA-V1\n» + payload), закрытый ключ — только у разработчика, не на сервере. В payload: seq (растёт с
//! каждой публикацией — старую ленту подсунуть нельзя), packages: версия, с какими APK работает (minShell…maxShell),
//! minAndroid, адреса, размер, SHA-256, список изменений.
//!
//! Пакет (ui.pak) — один файл: gzip( «PULSEOTA1\n», длина заголовка u32le, заголовок JSON, данные ). В заголовке все файлы
//! интерфейса с SHA-256; у неизменившихся данных нет («inherit») — они берутся из APK, если их сумма там та же.
//!
//! Папка ota/ в данных программы: state.json (пишется через временный файл), <версия>-<сумма>/ui.pak, part/ (докачка).
//! Переключение — одна запись state.json после полной проверки, половины обновления не бывает. Новая версия на испытании:
//! интерфейс должен сам сообщить «я открылся» (ota_ok). Не сообщил — возвращается прежняя.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::updater::{good, newer};

const FEEDS: [&str; 2] = ["https://raw.githubusercontent.com/oqelon/pulsmusic.develop/main/updates/ota/android.json", "https://cdn.jsdelivr.net/gh/oqelon/pulsmusic.develop@main/updates/ota/android.json"];
const MAGIC: &[u8] = b"PULSEOTA1\n";
const MAX_PAK: u64 = 64 << 20;
/// сколько запусков подряд новая версия может не ответить «открылась», прежде чем вернётся прежняя
const TRIES: u32 = 2;
/// после стольких неудач пакет больше не предлагается
const BAD: u32 = 2;

/// Проверка на эмуляторе (CI): своя лента и одноразовый ключ. Задаются при сборке и только у тестовых сборок;
/// в выпуск не попадают (.github/workflows/tauri-android.yml)
const TEST_URL: Option<&str> = option_env!("PULSE_OTA_TEST_URL");
const TEST_KEY: Option<&str> = option_env!("PULSE_OTA_TEST_KEY");
fn key() -> &'static str { match TEST_KEY { Some(k) if !k.is_empty() => k, _ => crate::updater::KEY } }
fn feeds() -> Vec<String> { match TEST_URL { Some(u) if !u.is_empty() => vec![u.into()], _ => FEEDS.iter().map(|s| s.to_string()).collect() } }

pub type Files = HashMap<String, Option<Arc<[u8]>>>;
type Emb<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn sha(b: &[u8]) -> String { hex(&Sha256::digest(b)) }

// ——— лента ———

#[derive(Clone, Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Pkg { pub version: String, pub min_shell: String, pub max_shell: String, pub min_android: u32, pub urls: Vec<String>, pub size: u64, pub sha256: String, pub notes: Vec<String>, pub mandatory: bool, pub date: String }
#[derive(Clone, Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Feed { pub seq: u64, pub channel: String, pub min_supported: String, pub packages: Vec<Pkg> }

pub fn parse_feed(raw: &[u8], key: &str) -> Result<Feed, String> {
    let j: Value = serde_json::from_slice(raw).map_err(|_| "лента обновлений повреждена")?;
    let (p, s) = (j["payload"].as_str().unwrap_or(""), j["sig"].as_str().unwrap_or(""));
    if p.is_empty() || !good(&format!("PULSE-OTA-V1\n{p}"), s, key) { return Err("подпись ленты обновлений не сошлась".into()); }
    let f: Feed = serde_json::from_str(p).map_err(|_| "лента обновлений не читается")?;
    if f.channel != "android" { return Err("лента обновлений не для Android".into()); }
    Ok(f)
}

fn fits(min: &str, max: &str, shell: &str) -> bool { !min.is_empty() && !newer(min, shell) && (max.is_empty() || !newer(shell, max)) }
/// самый новый пакет, который подходит этой программе (APK версии shell), новее показанного сейчас и не признан негодным
pub fn pick<'a>(f: &'a Feed, shell: &str, cur: &str, sdk: u32, bad: &BTreeMap<String, u32>) -> Option<&'a Pkg> {
    f.packages.iter().filter(|p| p.sha256.len() == 64 && p.size > 0 && p.size <= MAX_PAK && !p.urls.is_empty() && fits(&p.min_shell, &p.max_shell, shell)
        && sdk >= p.min_android && newer(&p.version, cur) && bad.get(&p.sha256).copied().unwrap_or(0) < BAD)
        .reduce(|b, p| if newer(&p.version, &b.version) { p } else { b })
}

// ——— пакет ———

#[derive(Deserialize)]
struct Head { version: String, files: Vec<HFile> }
#[derive(Deserialize)]
struct HFile { p: String, sha256: String, #[serde(default)] size: usize, #[serde(default)] off: Option<usize> }

/// разобрать и проверить пакет целиком: сумма пакета, каждый файл, а неизменившиеся — с файлами этого APK
pub fn open_pak(raw: &[u8], want: &str, version: &str, emb: Emb) -> Result<Files, String> {
    if sha(raw) != want { return Err("файл обновления повреждён".into()); }
    let mut d = Vec::new();
    flate2::read::GzDecoder::new(raw).take(MAX_PAK + 1).read_to_end(&mut d).map_err(|_| "файл обновления не распаковался")?;
    if d.len() as u64 > MAX_PAK || !d.starts_with(MAGIC) || d.len() < MAGIC.len() + 4 { return Err("файл обновления не читается".into()); }
    let b = &d[MAGIC.len()..];
    let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let head = b.get(4..4usize.saturating_add(n)).ok_or("файл обновления не читается")?;
    let h: Head = serde_json::from_slice(head).map_err(|_| "файл обновления не читается")?;
    if h.version != version { return Err("версия в файле обновления не та, что в ленте".into()); }
    let data = &b[4 + n..];
    let mut out = Files::new();
    for f in h.files {
        if f.p.is_empty() || f.p.starts_with('/') || f.p.contains('\\') || f.p.split('/').any(|x| x == ".." || x.is_empty()) { return Err("в обновлении недопустимое имя файла".into()); }
        let k = format!("/{}", f.p);
        match f.off {
            Some(o) => {
                let x = o.checked_add(f.size).and_then(|e| data.get(o..e)).ok_or("файл обновления обрезан")?;
                if sha(x) != f.sha256 { return Err(format!("в обновлении повреждён {}", f.p)); }
                out.insert(k, Some(Arc::from(x)));
            }
            None => {
                if emb(&k).map(|x| sha(&x)).as_deref() != Some(f.sha256.as_str()) { return Err("это обновление — для другой сборки программы".into()); }
                out.insert(k, None);
            }
        }
    }
    if !matches!(out.get("/index.html"), Some(Some(_))) || !out.contains_key("/app.js") { return Err("в обновлении нет интерфейса".into()); }
    Ok(out)
}

// ——— что стоит на диске ———

#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Slot { pub version: String, pub sha: String, pub min_shell: String, pub max_shell: String, pub ok: bool, pub boots: u32 }
impl Slot { fn dir(&self) -> String { format!("{}-{}", self.version.replace(|c: char| !c.is_ascii_alphanumeric() && c != '.', "_"), &self.sha[..self.sha.len().min(12)]) } }
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct State { pub seq: u64, pub cur: Option<Slot>, pub prev: Option<Slot>, pub staged: Option<Slot>, pub bad: BTreeMap<String, u32>, pub rolled: Option<String> }

pub struct Store { pub dir: PathBuf, pub shell: String, pub st: State, pub files: Option<Arc<Files>> }

fn write_atomic(p: &Path, b: &[u8]) -> std::io::Result<()> {
    let t = p.with_extension("tmp");
    { let mut f = std::fs::File::create(&t)?; f.write_all(b)?; f.sync_all()?; }
    std::fs::rename(&t, p)
}

impl Store {
    /// запуск программы: прочитать состояние, включить скачанное заранее, вернуть прежнее, если новое дважды не открылось
    pub fn open(dir: PathBuf, shell: &str, emb: Emb) -> Store {
        let st = std::fs::read(dir.join("state.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut s = Store { dir, shell: shell.into(), st, files: None };
        // поставили APK новее — его интерфейс и есть самый новый; пакет от другого APK не подходит
        let live = |x: &Slot, sh: &str| newer(&x.version, sh) && fits(&x.min_shell, &x.max_shell, sh);
        for x in [&mut s.st.cur, &mut s.st.prev, &mut s.st.staged] { if x.as_ref().map_or(false, |v| !live(v, shell)) { *x = None; } }
        if s.st.staged.is_some() { let _ = s.activate(emb); }
        else if let Some(c) = s.st.cur.clone() {
            if !c.ok && c.boots >= TRIES { s.rollback(emb); }
            else if s.load(&c, emb).is_err() { s.rollback(emb); }
            else if !c.ok { if let Some(x) = s.st.cur.as_mut() { x.boots += 1; } }
        }
        let _ = s.save(); s.clean(); s
    }
    pub fn version(&self) -> String { self.st.cur.as_ref().map(|c| c.version.clone()).unwrap_or_else(|| self.shell.clone()) }
    fn save(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).and_then(|_| write_atomic(&self.dir.join("state.json"), &serde_json::to_vec(&self.st).unwrap_or_default())).map_err(|e| format!("Не получилось сохранить обновление: {e}"))
    }
    fn pak(&self, s: &Slot) -> PathBuf { self.dir.join(s.dir()).join("ui.pak") }
    fn load(&mut self, s: &Slot, emb: Emb) -> Result<(), String> {
        let raw = std::fs::read(self.pak(s)).map_err(|_| "файл обновления не найден")?;
        self.files = Some(Arc::new(open_pak(&raw, &s.sha, &s.version, emb)?)); Ok(())
    }
    /// проверенный файл встаёт рядом с работающей версией и ждёт перезапуска
    pub fn stage(&mut self, p: &Pkg, file: &Path, emb: Emb) -> Result<(), String> {
        let raw = std::fs::read(file).map_err(|e| e.to_string())?;
        open_pak(&raw, &p.sha256, &p.version, emb)?;
        let s = Slot { version: p.version.clone(), sha: p.sha256.clone(), min_shell: p.min_shell.clone(), max_shell: p.max_shell.clone(), ok: false, boots: 0 };
        let to = self.pak(&s);
        std::fs::create_dir_all(to.parent().unwrap_or(&self.dir)).map_err(|e| e.to_string())?;
        std::fs::rename(file, &to).map_err(|e| e.to_string())?;
        let was = self.st.staged.replace(s);
        if let Err(e) = self.save() { self.st.staged = was; return Err(e); }
        Ok(())
    }
    /// переключиться на скачанное. Не читается — работает прежнее
    pub fn activate(&mut self, emb: Emb) -> Result<String, String> {
        let s = self.st.staged.take().ok_or("Обновление ещё не скачано")?;
        let old = self.files.clone();
        if let Err(e) = self.load(&s, emb) {
            *self.st.bad.entry(s.sha.clone()).or_default() += 1; self.files = old;
            if self.files.is_none() { if let Some(c) = self.st.cur.clone() { if self.load(&c, emb).is_err() { self.st.cur = None; } } }
            let _ = self.save(); return Err(e);
        }
        let v = s.version.clone(); let was = self.st.clone();
        if let Some(c) = self.st.cur.take() { if c.ok { self.st.prev = Some(c); } }
        self.st.cur = Some(Slot { boots: 1, ok: false, ..s }); self.st.rolled = None;
        if let Err(e) = self.save() { self.st = was; self.files = old; return Err(e); }
        Ok(v)
    }
    /// новая версия не открылась: прежняя, а если и её нет — та, что в APK
    pub fn rollback(&mut self, emb: Emb) {
        let Some(c) = self.st.cur.take() else { return };
        *self.st.bad.entry(c.sha.clone()).or_default() += 1; self.st.rolled = Some(c.version.clone()); self.files = None;
        if let Some(p) = self.st.prev.take() { if self.load(&p, emb).is_ok() { self.st.cur = Some(p); } }
        let _ = self.save();
    }
    /// интерфейс открылся. Возвращает (впервые ли у этой версии, версию, которую пришлось откатить)
    pub fn confirm(&mut self) -> (bool, Option<String>) {
        let mut first = false;
        if let Some(c) = self.st.cur.as_mut() { if !c.ok { c.ok = true; c.boots = 0; first = true; } }
        let r = self.st.rolled.take();
        if first || r.is_some() { let _ = self.save(); self.clean(); }
        (first, r)
    }
    /// лента: самая новая из полученных; старее уже виденной — не годится
    pub fn accept(&mut self, f: &Feed) -> bool {
        if f.seq < self.st.seq { return false; }
        if f.seq > self.st.seq { self.st.seq = f.seq; let _ = self.save(); }
        true
    }
    fn clean(&self) {
        let keep: Vec<String> = [&self.st.cur, &self.st.prev, &self.st.staged].into_iter().flatten().map(|s| s.dir()).collect();
        if let Ok(l) = std::fs::read_dir(&self.dir) { for e in l.flatten() { let n = e.file_name().to_string_lossy().to_string(); if e.path().is_dir() && n != "part" && !keep.contains(&n) { let _ = std::fs::remove_dir_all(e.path()); } } }
    }
}

// ——— скачивание с докачкой ———

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().user_agent("PulseAndroid (Tauri)").connect_timeout(Duration::from_secs(12)).read_timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())
}
async fn nap(ms: u64) { let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(Duration::from_millis(ms))).await; }

/// Скачать пакет в part/<сумма>.part. Связь оборвалась — продолжаем с того же места, в том числе после перезапуска программы.
pub async fn download(p: &Pkg, dir: &Path, pause: u64, progress: &(dyn Fn(f64) + Send + Sync)) -> Result<PathBuf, String> {
    let pd = dir.join("part"); std::fs::create_dir_all(&pd).map_err(|e| e.to_string())?;
    let file = pd.join(format!("{}.part", p.sha256));
    if let Ok(l) = std::fs::read_dir(&pd) { for e in l.flatten() { if e.path() != file { let _ = std::fs::remove_file(e.path()); } } }   // недокачанное от прошлых версий
    let c = client()?; let (mut fails, mut whole, mut k, mut last) = (0u32, 0u32, 0usize, String::new());
    loop {
        let have = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        if have > p.size { let _ = std::fs::remove_file(&file); continue; }
        if have == p.size {
            let raw = std::fs::read(&file).map_err(|e| e.to_string())?;
            if sha(&raw) == p.sha256 { return Ok(file); }
            let _ = std::fs::remove_file(&file); whole += 1; k += 1;
            if whole >= 2 { return Err("Обновление скачалось с ошибкой. Попробуйте ещё раз".into()); }
            continue;
        }
        if fails >= 5 { return Err(format!("Обновление не докачалось — проверьте интернет и нажмите «Повторить» ({last})")); }
        let mut rq = c.get(&p.urls[k % p.urls.len()]);
        if have > 0 { rq = rq.header("Range", format!("bytes={have}-")); }
        let mut grew = false;
        match rq.send().await {
            Ok(mut r) if r.status().is_success() => {
                let part = r.status().as_u16() == 206 && have > 0
                    && r.headers().get("content-range").and_then(|v| v.to_str().ok()).map_or(false, |v| v.starts_with(&format!("bytes {have}-")));
                let mut got = if part { have } else { 0 };
                let mut f = std::fs::OpenOptions::new().create(true).write(true).append(part).truncate(!part).open(&file).map_err(|e| e.to_string())?;
                loop {
                    match r.chunk().await {
                        Ok(Some(b)) => { let n = b.len().min((p.size - got) as usize); f.write_all(&b[..n]).map_err(|e| e.to_string())?; got += n as u64; grew |= got > have; progress(got as f64 / p.size as f64); if got >= p.size { break; } }
                        Ok(None) => { last = "связь прервалась".into(); break; }
                        Err(_) => { last = "связь прервалась".into(); break; }
                    }
                }
                f.sync_all().map_err(|e| e.to_string())?;
                if got >= p.size { continue; }
            }
            Ok(r) => { last = format!("ответ {}", r.status().as_u16()); if r.status().as_u16() == 416 { let _ = std::fs::remove_file(&file); } }
            Err(_) => last = "нет связи".into(),
        }
        k += 1; if grew { fails = 1; } else { fails += 1; }
        nap(pause * fails as u64).await;
    }
}

pub async fn feed(urls: &[String], key: &str) -> Result<Feed, String> {
    let c = client()?; let mut best: Option<Feed> = None; let mut last = "нет связи с сервером обновлений".to_string();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let hs: Vec<_> = urls.iter().map(|u| { let rq = c.get(format!("{u}?t={t}")).timeout(Duration::from_secs(12)); tauri::async_runtime::spawn(async move { let r = rq.send().await.ok()?; if !r.status().is_success() { return None; } r.bytes().await.ok() }) }).collect();
    for h in hs { if let Ok(Some(b)) = h.await { match parse_feed(&b, key) { Ok(f) => if best.as_ref().map_or(true, |x| f.seq > x.seq) { best = Some(f) }, Err(e) => last = e } } }
    best.ok_or(last)
}

// ——— программа ———

static STORE: Mutex<Option<Store>> = Mutex::new(None);
static ACTIVE: RwLock<Option<Arc<Files>>> = RwLock::new(None);
fn with<T>(f: impl FnOnce(&mut Store) -> T) -> Option<T> {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner()); let s = g.as_mut()?; let r = f(s);
    if let Ok(mut a) = ACTIVE.write() { *a = s.files.clone(); }
    Some(r)
}
/// версия, которую видит человек: интерфейса, если он обновлён по воздуху, иначе программы
pub fn version(shell: &str) -> String { with(|s| s.version()).unwrap_or_else(|| shell.to_string()) }
pub fn ready() -> Option<String> { with(|s| s.st.staged.as_ref().map(|x| x.version.clone())).flatten() }

#[cfg(target_os = "android")]
mod app {
    use super::*;
    use std::borrow::Cow;
    use std::sync::OnceLock;
    use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
    use tauri::{Assets, Manager, Wry};

    static EMB: OnceLock<Box<dyn Assets<Wry>>> = OnceLock::new();
    pub struct Layer;
    impl Assets<Wry> for Layer {
        fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
            let a = ACTIVE.read().ok().and_then(|g| g.clone());
            match a.as_ref().map(|m| m.get(key.as_ref())) {
                Some(Some(Some(b))) => Some(Cow::Owned(b.to_vec())),
                Some(None) => None,
                _ => EMB.get()?.get(key),
            }
        }
        fn iter(&self) -> Box<AssetsIter<'_>> { match EMB.get() { Some(e) => e.iter(), None => Box::new(std::iter::empty()) } }
        fn csp_hashes(&self, p: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> { match EMB.get() { Some(e) => e.csp_hashes(p), None => Box::new(std::iter::empty()) } }
    }
    fn emb(k: &str) -> Option<Vec<u8>> { EMB.get()?.get(&AssetKey::from(k)).map(|x| x.into_owned()) }

    pub fn layer(ctx: &mut tauri::Context<Wry>) { let e = ctx.set_assets(Box::new(Layer)); let _ = EMB.set(e); }
    /// до открытия окна
    pub fn start(app: &tauri::AppHandle) {
        let Ok(d) = app.path().app_data_dir() else { return };
        let s = Store::open(d.join("ota"), &app.package_info().version.to_string(), &emb);
        let trial = s.st.cur.as_ref().map_or(false, |c| !c.ok);
        if let Ok(mut g) = STORE.lock() { *g = Some(s); }
        with(|_| ());
        if trial { watch(app.clone()); }
    }
    fn sdk() -> u32 {
        extern "C" { fn __system_property_get(name: *const std::ffi::c_char, value: *mut std::ffi::c_char) -> i32; }
        let mut b = [0u8; 92];
        let n = unsafe { __system_property_get(c"ro.build.version.sdk".as_ptr(), b.as_mut_ptr() as *mut _) };
        std::str::from_utf8(&b[..n.max(0) as usize]).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
    }
    static LAST: Mutex<Option<Pkg>> = Mutex::new(None);
    static MUST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    /// эта программа старше минимальной поддерживаемой: обновление обязательное
    pub fn must() -> bool { MUST.load(std::sync::atomic::Ordering::Relaxed) }
    /// Ok(None) — новее для этой программы ничего нет
    pub async fn check(shell: &str) -> Result<Option<Value>, String> {
        let f = feed(&feeds(), key()).await?;
        let sh = shell.to_string();
        let p = with(|s| { if !s.accept(&f) { return Err("сервер отдал старую ленту обновлений".to_string()); } let cur = s.version(); Ok(pick(&f, &sh, &cur, sdk(), &s.st.bad).cloned()) }).ok_or("хранилище обновлений недоступно")??;
        if let Ok(mut l) = LAST.lock() { *l = p.clone(); }
        let must = !f.min_supported.is_empty() && newer(&f.min_supported, shell);
        MUST.store(must, std::sync::atomic::Ordering::Relaxed);
        Ok(p.map(|p| json!({ "version": p.version, "available": true, "notes": p.notes, "size": p.size, "date": p.date, "needInstaller": false, "engine": false, "ota": true, "mandatory": p.mandatory || must,
            "ready": ready().as_deref() == Some(p.version.as_str()), "packaged": true })))
    }
    pub async fn prepare(progress: &(dyn Fn(f64, &str) + Send + Sync)) -> Result<Value, String> {
        let p = LAST.lock().ok().and_then(|l| l.clone()).ok_or("У вас уже последняя версия")?;
        let done = json!({ "version": p.version, "engine": false, "ota": true, "admin": false });
        if ready().as_deref() == Some(p.version.as_str()) { return Ok(done); }
        let dir = with(|s| s.dir.clone()).ok_or("хранилище обновлений недоступно")?;
        let label = format!("Скачиваю версию {}", p.version);
        progress(0.0, &label);
        let f = download(&p, &dir, 1500, &|x| progress(x * 0.9, &label)).await?;
        progress(0.93, "Проверяю файлы");
        let r = tauri::async_runtime::spawn_blocking(move || with(|s| { let r = s.stage(&p, &f, &emb); if r.is_err() { let _ = std::fs::remove_file(&f); *s.st.bad.entry(p.sha256.clone()).or_default() += 1; let _ = s.save(); } r })).await.map_err(|e| e.to_string())?;
        r.ok_or("хранилище обновлений недоступно")??;
        progress(1.0, "Готово");
        Ok(done)
    }
    /// перезапустить только интерфейс: программа, служба воспроизведения и звук продолжают работать
    pub fn apply(app: &tauri::AppHandle) -> Value {
        match with(|s| s.activate(&emb)) {
            Some(Ok(v)) => { reload(app); watch(app.clone()); json!({ "ok": true, "ota": true, "version": v }) }
            Some(Err(e)) => json!({ "error": e }),
            None => json!({ "error": "Обновление ещё не скачано" }),
        }
    }
    fn reload(app: &tauri::AppHandle) {
        let Some(w) = app.get_webview_window("main") else { return };
        let t = crate::ota_token(app);
        let base = w.url().ok().map(|u| format!("{}://{}", u.scheme(), u.host_str().unwrap_or("tauri.localhost"))).filter(|b| b.ends_with("tauri.localhost")).unwrap_or_else(|| "http://tauri.localhost".into());
        // ?u= — новый адрес страницы: WebView загружает её заново, а не берёт из памяти. Токен — как после входа (мост убирает его из адреса)
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        if let Ok(u) = format!("{base}/index.html?u={n}#pulse-token={}", if t.is_empty() { "none" } else { t.as_str() }).parse::<tauri::Url>() { let _ = w.navigate(u); }
    }
    /// новая версия на испытании: за 45 с интерфейс не ответил — прежняя возвращается сама
    fn watch(app: tauri::AppHandle) {
        let id = with(|s| s.st.cur.as_ref().map(|c| c.sha.clone())).flatten();
        std::thread::spawn(move || {
            for _ in 0..45 { std::thread::sleep(Duration::from_secs(1)); if with(|s| s.st.cur.as_ref().map_or(true, |c| c.ok || Some(&c.sha) != id.as_ref())).unwrap_or(true) { return; } }
            with(|s| s.rollback(&emb)); reload(&app);
        });
    }
    pub fn confirm() -> Value { with(|s| { let (first, r) = s.confirm(); json!({ "version": s.version(), "first": first, "rolled": r }) }).unwrap_or(Value::Null) }
}
#[cfg(target_os = "android")]
pub use app::*;
#[cfg(not(target_os = "android"))]
pub fn confirm() -> Value { Value::Null }

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    fn b64(b: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        b.chunks(3).map(|c| { let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; (0..4).map(|i| if i > c.len() { '=' } else { A[(n >> (18 - 6 * i)) as usize & 63] as char }).collect::<String>() }).collect()
    }
    fn keys() -> (ed25519_dalek::SigningKey, String) { let k = ed25519_dalek::SigningKey::from_bytes(&[7; 32]); let p = b64(k.verifying_key().as_bytes()); (k, p) }
    fn signed(payload: Value) -> Vec<u8> { use ed25519_dalek::Signer; let p = payload.to_string(); let s = b64(&keys().0.sign(format!("PULSE-OTA-V1\n{p}").as_bytes()).to_bytes()); json!({ "payload": p, "sig": s }).to_string().into_bytes() }
    fn emb(k: &str) -> Option<Vec<u8>> { match k { "/index.html" => Some(b"old".to_vec()), "/app.js" => Some(b"oldjs".to_vec()), "/dj/1.wav" => Some(b"voice".to_vec()), _ => None } }
    /// пакет: index и app.js новые, реплика DJ — из APK. Наполнитель — чтобы было что обрывать
    fn pak(ver: &str, wav: &[u8], fill: usize) -> Vec<u8> {
        let idx = format!("<html>{ver}").into_bytes(); let mut x = 1u32;
        let js: Vec<u8> = (0..fill.max(8)).map(|_| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 24) as u8 }).collect();
        let h = json!({ "version": ver, "files": [ { "p": "index.html", "sha256": sha(&idx), "size": idx.len(), "off": 0 }, { "p": "app.js", "sha256": sha(&js), "size": js.len(), "off": idx.len() }, { "p": "dj/1.wav", "sha256": sha(wav) } ] }).to_string();
        let mut d = MAGIC.to_vec(); d.extend((h.len() as u32).to_le_bytes()); d.extend(h.as_bytes()); d.extend(idx); d.extend(js);
        let mut g = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()); g.write_all(&d).unwrap(); g.finish().unwrap()
    }
    fn pkg(ver: &str, raw: &[u8], url: &str) -> Pkg { Pkg { version: ver.into(), min_shell: "0.81.0".into(), urls: vec![url.into()], size: raw.len() as u64, sha256: sha(raw), ..Default::default() } }
    fn tmp(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("pulse-ota-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
    fn put(s: &mut Store, ver: &str) -> Result<(), String> { let r = pak(ver, b"voice", 64); let f = s.dir.join("x"); std::fs::write(&f, &r).unwrap(); s.stage(&pkg(ver, &r, "u"), &f, &emb) }
    fn index(s: &Store) -> Option<String> { s.files.as_ref().map(|m| String::from_utf8(m["/index.html"].as_ref().unwrap().to_vec()).unwrap()) }

    /// сервер, который отдаёт не больше cut байт за раз и рвёт связь
    fn server(body: Vec<u8>, cut: usize, ranges: bool) -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let u = format!("http://{}/ui.pak", l.local_addr().unwrap());
        let (hits, sent) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0))); let (h2, s2) = (hits.clone(), sent.clone());
        std::thread::spawn(move || for c in l.incoming() {
            let Ok(mut c) = c else { return }; h2.fetch_add(1, SeqCst);
            let mut q = Vec::new(); let mut b = [0u8; 1024]; while !q.windows(4).any(|w| w == b"\r\n\r\n") { match c.read(&mut b) { Ok(n) if n > 0 => q.extend(&b[..n]), _ => break } }
            let q = String::from_utf8_lossy(&q).to_lowercase();
            let from = if ranges { q.split("range: bytes=").nth(1).and_then(|x| x.split('-').next()).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0) } else { 0 };
            let rest = &body[from..]; let n = rest.len().min(cut);
            let st = if from > 0 { format!("206 Partial Content\r\nContent-Range: bytes {from}-{}/{}", body.len() - 1, body.len()) } else { "200 OK".into() };
            let _ = c.write_all(format!("HTTP/1.1 {st}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len()).as_bytes()); let _ = c.write_all(&rest[..n]); let _ = c.flush(); s2.fetch_add(n, SeqCst);
        });
        (u, hits, sent)
    }
    fn run<T>(f: impl std::future::Future<Output = T>) -> T { tauri::async_runtime::block_on(f) }

    #[test]
    fn feed_signature_and_replay() {
        let (_, p) = keys(); let good_f = signed(json!({ "seq": 5, "channel": "android", "packages": [] }));
        assert_eq!(parse_feed(&good_f, &p).unwrap().seq, 5);
        assert!(parse_feed(&good_f, crate::updater::KEY).is_err(), "чужой ключ");
        let t = String::from_utf8(good_f).unwrap().replace("\\\"seq\\\":5", "\\\"seq\\\":6"); assert!(t.contains(":6")); assert!(parse_feed(t.as_bytes(), &p).is_err(), "подмена");
        assert!(parse_feed(b"{}", &p).is_err());
        let d = tmp("replay"); let mut s = Store::open(d.clone(), "0.81.0", &emb);
        assert!(s.accept(&Feed { seq: 5, ..Default::default() })); assert!(!s.accept(&Feed { seq: 4, ..Default::default() }), "старая лента");
        assert!(!Store::open(d, "0.81.0", &emb).accept(&Feed { seq: 4, ..Default::default() }), "и после перезапуска");
    }
    #[test]
    fn picks_only_compatible() {
        let r = pak("1", b"voice", 8); let mk = |v: &str, a: &str, b: &str, sdk| Pkg { min_shell: a.into(), max_shell: b.into(), min_android: sdk, ..pkg(v, &r, "u") };
        let f = Feed { packages: vec![mk("0.81.2", "0.81.0", "0.81.9", 0), mk("0.81.1", "0.81.0", "", 0), mk("0.82.3", "0.82.0", "", 0), mk("0.81.4", "0.81.0", "", 40)], ..Default::default() };
        let v = |sh: &str, cur: &str| pick(&f, sh, cur, 34, &BTreeMap::new()).map(|p| p.version.clone());
        assert_eq!(v("0.81.0", "0.81.0").as_deref(), Some("0.81.2")); assert_eq!(v("0.81.0", "0.81.2"), None);
        assert_eq!(v("0.82.0", "0.82.0").as_deref(), Some("0.82.3")); assert_eq!(v("0.80.0", "0.80.0"), None, "старому APK новый пакет не предлагается");
        assert!(pick(&f, "0.81.0", "0.81.0", 34, &BTreeMap::from([(sha(&r), BAD)])).is_none());
    }
    #[test]
    fn one_ota_to_another_and_apk_wins() {
        let d = tmp("chain"); let mut s = Store::open(d.clone(), "0.81.0", &emb); assert_eq!(s.version(), "0.81.0");
        put(&mut s, "0.81.1").unwrap(); assert_eq!(s.version(), "0.81.0", "до перезапуска работает прежняя");
        assert_eq!(s.activate(&emb).unwrap(), "0.81.1"); assert_eq!(index(&s).unwrap(), "<html>0.81.1"); assert!(s.files.as_ref().unwrap()["/dj/1.wav"].is_none());
        assert_eq!(s.confirm(), (true, None)); assert_eq!(s.confirm(), (false, None));
        put(&mut s, "0.81.2").unwrap(); let mut s = Store::open(d.clone(), "0.81.0", &emb);   // скачано заранее — включается при запуске
        assert_eq!(index(&s).unwrap(), "<html>0.81.2"); s.confirm();
        assert_eq!(Store::open(d.clone(), "0.81.0", &emb).version(), "0.81.2");
        let s = Store::open(d.clone(), "0.82.0", &emb); assert_eq!(s.version(), "0.82.0"); assert!(s.files.is_none(), "APK новее — его интерфейс"); assert_eq!(std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.path().is_dir()).count(), 0);
    }
    #[test]
    fn rolls_back_when_ui_does_not_open() {
        let d = tmp("roll"); let mut s = Store::open(d.clone(), "0.81.0", &emb);
        put(&mut s, "0.81.1").unwrap(); s.activate(&emb).unwrap(); s.confirm();
        put(&mut s, "0.81.2").unwrap(); s.activate(&emb).unwrap(); drop(s);          // открылась и не ответила
        assert_eq!(Store::open(d.clone(), "0.81.0", &emb).version(), "0.81.2");      // вторая попытка
        let mut s = Store::open(d.clone(), "0.81.0", &emb); assert_eq!(s.version(), "0.81.1"); assert_eq!(index(&s).unwrap(), "<html>0.81.1");
        assert_eq!(s.confirm().1.as_deref(), Some("0.81.2"));
        s.rollback(&emb); assert_eq!(s.version(), "0.81.0", "прежней нет — интерфейс из APK"); assert!(s.files.is_none());
    }
    #[test]
    fn broken_file_on_disk_and_wrong_shell() {
        let d = tmp("disk"); let mut s = Store::open(d.clone(), "0.81.0", &emb); put(&mut s, "0.81.1").unwrap(); s.activate(&emb).unwrap(); s.confirm();
        let f = s.pak(s.st.cur.as_ref().unwrap()); let mut b = std::fs::read(&f).unwrap(); let n = b.len() / 2; b[n] ^= 1; std::fs::write(&f, b).unwrap();
        assert_eq!(Store::open(d.clone(), "0.81.0", &emb).version(), "0.81.0");
        std::fs::write(d.join("state.json"), b"{\"cur\":").unwrap(); assert_eq!(Store::open(d.clone(), "0.81.0", &emb).version(), "0.81.0", "состояние обрезано");
        // реплика DJ, которую пакет берёт из APK, в этом APK другая
        let r = pak("0.81.3", b"other", 64); let mut s = Store::open(d.clone(), "0.81.0", &emb); let x = d.join("x"); std::fs::write(&x, &r).unwrap();
        assert!(s.stage(&pkg("0.81.3", &r, "u"), &x, &emb).is_err()); assert!(s.st.staged.is_none()); assert_eq!(s.version(), "0.81.0");
        assert!(open_pak(&r[..r.len() - 9], &sha(&r), "0.81.3", &emb).is_err()); assert!(open_pak(&r, &sha(&r), "0.81.4", &emb).is_err());
    }
    #[test]
    fn resumes_after_breaks() {
        let r = pak("0.81.1", b"voice", 200_000); let d = tmp("resume");
        let (u, hits, sent) = server(r.clone(), 70_000, true); let p = pkg("0.81.1", &r, &u);
        let f = run(download(&p, &d, 1, &|_| ())).unwrap(); assert_eq!(std::fs::read(&f).unwrap(), r);
        assert!(hits.load(SeqCst) >= 3); assert_eq!(sent.load(SeqCst), r.len(), "лишнего не скачано: продолжали с места");
        // программу закрыли посреди загрузки — докачивает остаток
        std::fs::write(&f, &r[..150_000]).unwrap(); let (u, _, sent) = server(r.clone(), usize::MAX, true);
        run(download(&pkg("0.81.1", &r, &u), &d, 1, &|_| ())).unwrap(); assert_eq!(sent.load(SeqCst), r.len() - 150_000);
        // сервер не умеет продолжать — с начала
        std::fs::write(&f, &r[..1000]).unwrap(); let (u, _, _) = server(r.clone(), usize::MAX, false);
        assert_eq!(std::fs::read(run(download(&pkg("0.81.1", &r, &u), &d, 1, &|_| ())).unwrap()).unwrap(), r);
    }
    #[test]
    fn bad_downloads_do_not_touch_current() {
        let r = pak("0.81.1", b"voice", 5000); let mut x = r.clone(); x[r.len() / 2] ^= 1; let d = tmp("bad");
        let (u, _, _) = server(x, usize::MAX, true); let mut s = Store::open(d.clone(), "0.81.0", &emb);
        assert!(run(download(&pkg("0.81.1", &r, &u), &d, 1, &|_| ())).is_err(), "повреждён");
        assert!(run(download(&pkg("0.81.1", &r, "http://127.0.0.1:9/x"), &d, 1, &|_| ())).is_err(), "нет связи");
        assert!(s.activate(&emb).is_err()); assert_eq!(s.version(), "0.81.0"); assert!(s.files.is_none());
    }
}
