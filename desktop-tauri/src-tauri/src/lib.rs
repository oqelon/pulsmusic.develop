// Пульс на Tauri 2 — ТЕСТОВАЯ сборка (миграция с Electron).
//
// Этап 2: окно «Лаборатория звука» и схема pulsetest:// (тестовые файлы) — проверка звука WebKit на macOS.
// Этап 3: звук Пульса отдаёт Rust, а не Node:
//  • pulseya://s/<id>  — звук Яндекса: запрос к серверу кусками, расшифровка FLAC (AES-CTR) на лету (yastream.rs);
//  • pulsefile://a/<id> и pulsefile://c/<id> — свои файлы и обложки, в том числе кусок образа диска как WAV (localfile.rs).
// Этап 4: окно Пульс — интерфейс 0.38.0 без изменений и настоящий Яндекс: тот же yandex.js в окне (мост
// pulse-bridge.js, запросы через tauri-plugin-http), ссылки на звук — в pulseya://, токен — в Связке ключей.
//
// Чего здесь ещё нет (следующие этапы): перенос данных (этап 5), разбор своих папок,
// CD, Discord, обновления (этап 6). Данные этой сборки хранятся отдельно (ru.pulse.desktop.tauritest) — обычный
// Пульс на Electron, его настройки, лайки и токен она не видит и не трогает.

mod apewv;
#[cfg(desktop)]
mod appicon;
#[cfg(desktop)]
mod live;
mod art;
mod cd;
mod dsd;
mod engine;
#[cfg(target_os = "android")]
mod native;
mod extras;
mod flacw;
mod lab;
mod ldb;
mod library;
mod localfile;
mod migrate;
mod offline;
mod resp;
mod sacd;
mod secrets;
mod ota;
mod updater;
mod yastream;
mod yaresolve;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use tauri::http::{header, Response, StatusCode};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;

// токен Яндекса — в Связке ключей macOS (Windows: диспетчер учётных данных), отдельно от Electron-версии
/// выпускная сборка (при сборке задан PULSE_RELEASE): без «Лаборатории», тестовых файлов и тестового канала
/// обновлений; окно Пульса открывается сразу. Тестовые сборки — как раньше.
pub const RELEASE: bool = option_env!("PULSE_RELEASE").is_some();
const KEY_USER: &str = "yandex-token";
const CHUNK: u64 = 4 * 1024 * 1024;
// 23.12 mp4 вернулся: медиатека теперь его разбирает (и отличает музыку от клипов).
// 0.44.1 ровно то, что разбирает медиатека (library::audio_codec): раньше тут были mp4, alac и caf — выбрать их было
// можно, но в «Мою музыку» они не попадали (а CAF на Windows не играет вовсе)
const AUDIO_EXT: &[&str] = &["flac", "mp3", "m4a", "m4b", "mp4", "aac", "ogg", "oga", "opus", "webm", "weba", "wav", "aif", "aiff", "aifc", "wv", "ape", "dsf", "dff"];

static PICK_SEQ: AtomicU64 = AtomicU64::new(1);

// имя тестового файла: только латиница, цифры, «-», «_», «.»; без путей
fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.len() < 80 && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn lab_media(app: &tauri::AppHandle) -> Option<PathBuf> { app.path().resource_dir().ok().map(|d| d.join("lab-media")) }

// pulsetest://localhost/test/<имя> — тестовые файлы «Лаборатории» (этап 2)
fn serve_test(app: &tauri::AppHandle, path: &str, range: Option<String>) -> Response<Vec<u8>> {
    if RELEASE { return resp::plain(StatusCode::NOT_FOUND, "нет"); }
    let n = path.trim_start_matches('/').strip_prefix("test/").unwrap_or("");
    if !safe_name(n) { return resp::plain(StatusCode::NOT_FOUND, "нет такого файла"); }
    let Some(fp) = lab_media(app).map(|d| d.join(n)) else { return resp::plain(StatusCode::NOT_FOUND, "нет папки") };
    let mut f = match File::open(&fp) { Ok(f) => f, Err(_) => return resp::plain(StatusCode::NOT_FOUND, "файл не открывается") };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let ext = fp.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let ct = match ext.as_str() { "opus" => "audio/ogg; codecs=opus", "wv" => "audio/x-wavpack", "enc" => "application/octet-stream", e => localfile::mime_of_ext(e) };
    let (start, end, partial) = match range.as_deref().and_then(resp::parse_want) {
        Some(w) => match resp::resolve(w, len) { Some((a, b)) => (a, resp::cap_end(w, a, b, CHUNK), true), None => return resp::not_satisfiable(&len.to_string()) },
        None => (0, len.saturating_sub(1), false),
    };
    let n = if len == 0 { 0 } else { end - start + 1 };
    let mut buf = vec![0u8; n as usize];
    if n > 0 && (f.seek(SeekFrom::Start(start)).is_err() || f.read_exact(&mut buf).is_err()) {
        return resp::plain(StatusCode::INTERNAL_SERVER_ERROR, "ошибка чтения");
    }
    resp::media(ct, buf, if partial { Some((start, len.to_string())) } else { None }, "no-store")
}

fn range_of(req: &tauri::http::Request<Vec<u8>>) -> Option<String> {
    req.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(|s| s.to_string())
}

// выбрать свои файлы: окно получает только номер, имя и адрес pulsefile://, путь остаётся в программе
#[cfg(mobile)]
#[tauri::command]
async fn pick_files(app: tauri::AppHandle) -> Result<Vec<serde_json::Value>, String> { let _ = app; Ok(vec![]) }
#[cfg(desktop)]
#[tauri::command]
async fn pick_files(app: tauri::AppHandle) -> Result<Vec<serde_json::Value>, String> {
    let picked = app.dialog().file().set_title("Выберите музыку для проверки").add_filter("Музыка", AUDIO_EXT).blocking_pick_files();
    let Some(list) = picked else { return Ok(vec![]) };
    let mut out = Vec::new();
    for fp in list.into_iter().take(50) {
        let Ok(p) = fp.into_path() else { continue };
        let id = format!("pick-{}", PICK_SEQ.fetch_add(1, Ordering::Relaxed));
        let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        localfile::register(&id, localfile::Src::File(p));
        out.push(serde_json::json!({ "id": id, "name": name, "size": size, "url": format!("pulsefile://a/{id}") }));
    }
    Ok(out)
}

#[cfg(mobile)]
#[tauri::command]
async fn save_report(app: tauri::AppHandle, text: String) -> Result<bool, String> { let _ = (app, text); Err("На телефоне отчёт пока не сохраняется".into()) }
#[cfg(desktop)]
#[tauri::command]
async fn save_report(app: tauri::AppHandle, text: String) -> Result<bool, String> {
    if text.len() > 5 * 1024 * 1024 { return Err("отчёт слишком большой".into()); }
    let Some(fp) = app.dialog().file().set_title("Сохранить отчёт").set_file_name("pulse-tauri-audio-report.txt").blocking_save_file() else { return Ok(false) };
    let p = fp.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&p, text).map_err(|e| e.to_string())?;
    Ok(true)
}

/// 0.63 «Поделиться картинкой»: сохранить готовую картинку трека (JPEG от окна) туда, куда выберет человек
#[cfg(mobile)]
#[tauri::command]
async fn save_image(app: tauri::AppHandle, name: String, data: Vec<u8>) -> Result<bool, String> { let _ = (app, name, data); Err("На телефоне картинка сохраняется через «Поделиться»".into()) }
#[cfg(desktop)]
#[tauri::command]
async fn save_image(app: tauri::AppHandle, name: String, data: Vec<u8>) -> Result<bool, String> {
    if data.is_empty() || data.len() > 20 * 1024 * 1024 { return Err("картинка пустая или слишком большая".into()); }
    let safe: String = name.chars().filter(|c| c.is_alphanumeric() || " -_.,()".contains(*c)).take(80).collect();
    let fname = if safe.trim().is_empty() { "Пульс.jpg".to_string() } else { format!("{}.jpg", safe.trim()) };
    let Some(fp) = app.dialog().file().set_title("Сохранить картинку").set_file_name(fname).add_filter("Картинка JPEG", &["jpg", "jpeg"]).blocking_save_file() else { return Ok(false) };
    let p = fp.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&p, data).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command(async)]
fn env_info(app: tauri::AppHandle) -> serde_json::Value {
    let mut os_ver = String::new();
    #[cfg(target_os = "macos")]
    {
        if let Ok(o) = std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion").output() {
            os_ver = String::from_utf8_lossy(&o.stdout).trim().to_string();
        }
    }
    serde_json::json!({ "os": std::env::consts::OS, "osVersion": os_ver, "arch": std::env::consts::ARCH, "app": app.package_info().version.to_string(), "build": option_env!("PULSE_BUILD").unwrap_or("местная"), "tauri": tauri::VERSION })
}

// Запасное место, если Связка ключей не сработала: файл в папке данных этой тестовой программы, доступ только у
// владельца (0600). Используется, только когда Связка ключей отказала, — и об этом пишется в журнал лаборатории.
fn token_file(app: &tauri::AppHandle) -> Option<PathBuf> { app.path().app_data_dir().ok().map(|d| d.join("yandex-token")) }

/// → (токен, как прочитали — для журнала). Где хранится — secrets.rs (Mac — защищённый файл, Windows — Диспетчер учётных данных)
#[cfg(target_os = "android")]
pub(crate) fn ota_token(app: &tauri::AppHandle) -> String { token_get(app).0 }
fn token_get(app: &tauri::AppHandle) -> (String, String) {
    let w = secrets::place();
    match secrets::get(KEY_USER) {
        Ok(Some(t)) => return (t.clone(), format!("{w}: токен есть (длина {})", t.len())),
        Ok(None) => {}
        Err(e) => {
            let f = token_file(app).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
            let f = f.trim().to_string();
            return (f.clone(), format!("{w}: ошибка «{e}»; запасной файл: {}", if f.is_empty() { "пусто".to_string() } else { format!("токен есть (длина {})", f.len()) }));
        }
    }
    let f = token_file(app).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let f = f.trim().to_string();
    if !f.is_empty() { return (f.clone(), format!("{w}: пусто; запасной файл: токен есть (длина {})", f.len())); }
    (String::new(), format!("{w}: токена нет"))
}

fn write_token_file(app: &tauri::AppHandle, t: &str) -> Result<(), String> {
    let p = token_file(app).ok_or("нет папки данных")?;
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    if t.is_empty() { let _ = std::fs::remove_file(&p); return Ok(()); }
    std::fs::write(&p, t).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)); }
    Ok(())
}

// сохранить токен (пустой — удалить), как secret:set в Electron-версии. → куда сохранилось (для журнала)
#[tauri::command(async)]
fn token_set(app: tauri::AppHandle, token: String) -> Result<String, String> {
    let t = token.trim();
    if t.len() > 4096 { return Err("слишком длинный токен".into()); }
    let w = secrets::place();
    if t.is_empty() {
        let _ = secrets::set(KEY_USER, "");
        let _ = write_token_file(&app, "");
        return Ok("удалён".into());
    }
    // в хранилище — и сразу проверяем, что читается обратно
    match secrets::set(KEY_USER, t).and_then(|_| secrets::get(KEY_USER)) {
        Ok(Some(back)) if back == t => { let _ = write_token_file(&app, ""); Ok(format!("{w} (длина {})", t.len())) }
        Ok(_) => { write_token_file(&app, t)?; Ok(format!("{w} вернул другое значение — сохранён в запасной файл")) }
        Err(x) => { write_token_file(&app, t)?; Ok(format!("{w}: ошибка «{x}» — сохранён в запасной файл")) }
    }
}

// ссылки на звук Яндекса (и ключ) → адрес pulseya:// (как ys.add в Electron-версии)
#[tauri::command]
fn ya_add(urls: Vec<String>, key: Option<String>, codec: Option<String>) -> Result<String, String> { yastream::add(urls, key, codec) }

// частота и разрядность играющего трека Яндекса (как ya:fmt в Electron-версии)
#[tauri::command]
fn ya_fmt(url: String) -> Option<yastream::Fmt> { yastream::fmt_of(&url) }

// тестовые потоки Яндекса для лаборатории
#[tauri::command]
fn lab_streams() -> Vec<serde_json::Value> {
    lab::STREAMS.iter().map(|s| serde_json::json!({ "id": s.id, "name": s.name, "url": format!("pulseya://s/{}", s.id), "plain": s.plain, "encrypted": s.key.is_some(), "chunk": s.chunk, "diag": s.diag })).collect()
}

// журнал запросов плеера к pulseya:// (диагностика)
#[tauri::command]
fn lab_ya_log(id: String) -> Vec<yastream::LogRow> { yastream::log_of(&id) }

// последние треки Яндекса, которые играл Пульс (опыт с перемоткой в лаборатории)
#[tauri::command]
fn lab_ya_recent() -> Vec<String> { yastream::recent(3) }

// последние запросы плеера ко всем трекам Яндекса (диагностика перемотки)
#[tauri::command]
fn lab_ya_log_last() -> Vec<yastream::LogRow> { yastream::log_last(150) }

// сборка для проверки в CI: ключи браузера одни на все окна — с разными WebView2 второе окно не открывает
#[cfg(all(target_os = "windows", feature = "qa-cdp"))]
const QA_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --remote-debugging-port=9222";
// токен из адреса, на который Яндекс возвращает после входа: «…#access_token=<токен>&token_type=…»
fn token_from_url(u: &str) -> Option<String> {
    let i = u.find("access_token=")? + "access_token=".len();
    let t: String = u[i..].chars().take_while(|c| *c != '&' && *c != '#').collect();
    let ok = (10..=300).contains(&t.len()) && t.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if ok { Some(t) } else { None }
}

// Вход в Яндекс прямо в программе: окно с той же страницей oauth.yandex.ru, что открывалась в браузере (тот же
// client_id). Когда Яндекс возвращает на адрес с access_token, программа сама забирает токен — копировать и вставлять
// ничего не нужно. Окно входа — обычная страница Яндекса, доступа к программе у неё нет; токен сохраняется в
// Связку ключей, окно Пульса открывается заново и входит с ним.
// 0.61 Причина вылета после входа: окно Пульса пересоздаётся (токен передаётся в окно только при его открытии),
// а между закрытием старого и открытием нового у программы не оставалось ни одного окна — Tauri в этот момент
// завершает программу (ExitRequested без кода), и новое окно уже не открывалось. Теперь на время пересоздания
// выход отменяется (RELOGIN, см. run()), токен сохраняется не в обработчике навигации (там нельзя долго ждать —
// Связка ключей может спросить разрешение), а в отдельном потоке; повторный адрес с токеном не обрабатывается.
static RELOGIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// ——— Android: одно окно на весь экран. Вход в Яндекс — в этом же окне: страница входа Яндекса открывается
// вместо интерфейса, адрес с токеном перехватывается (как в окне входа на компьютере), токен сохраняется,
// и интерфейс открывается снова — токен передаётся ему в адресе (#pulse-token=…, мост сразу убирает его из адреса).
#[cfg(mobile)]
static MLOGIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(mobile)]
static APP_URL: Mutex<Option<String>> = Mutex::new(None);
#[cfg(mobile)]
#[tauri::command]
async fn open_ui(app: tauri::AppHandle) -> Result<(), String> {
    if app.get_webview_window("main").is_some() { return Ok(()); }
    let (t, info) = token_get(&app);
    let tok = serde_json::to_string(&t).unwrap_or_else(|_| "\"\"".into());
    let info = serde_json::to_string(&info).unwrap_or_else(|_| "\"\"".into());
    let h = app.clone();
    WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .initialization_script(format!("window.__PULSE_TOKEN__ = {tok}; window.__PULSE_TOKEN_INFO__ = {info};"))
        .on_navigation(move |u| nav_guard(&h, u))
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[cfg(mobile)]
#[tauri::command]
async fn ya_login(app: tauri::AppHandle) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("окно Пульса не найдено")?;
    if let Ok(u) = w.url() { if let Ok(mut g) = APP_URL.lock() { *g = Some(format!("{}://{}", u.scheme(), u.host_str().unwrap_or("tauri.localhost"))); } }
    MLOGIN.store(true, Ordering::SeqCst);
    let url = "https://oauth.yandex.ru/authorize?response_type=token&client_id=23cabbbdc6cd418abb4b39c32c41195d".parse::<tauri::Url>().map_err(|e| e.to_string())?;
    w.navigate(url).map_err(|e| e.to_string())
}
#[cfg(mobile)]
async fn finish_login_mobile(app: tauri::AppHandle, t: String) {
    let (a, t2) = (app.clone(), t.clone());
    let saved = tauri::async_runtime::spawn_blocking(move || token_set(a, t2)).await.map(|r| r.is_ok()).unwrap_or(false);
    let base = APP_URL.lock().ok().and_then(|g| g.clone()).unwrap_or_else(|| "http://tauri.localhost".into());
    // токен проверен token_from_url: только латиница, цифры, «_» и «-» — в адрес кладётся как есть
    let u = if saved { format!("{base}/index.html#pulse-token={t}") } else { format!("{base}/index.html#pulse-login=fail") };
    if let (Some(w), Ok(url)) = (app.get_webview_window("main"), u.parse::<tauri::Url>()) { let _ = w.navigate(url); }
}

#[cfg(desktop)]
#[tauri::command]
async fn ya_login(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("login") { let _ = w.show(); let _ = w.set_focus(); return Ok(()); }
    let url = "https://oauth.yandex.ru/authorize?response_type=token&client_id=23cabbbdc6cd418abb4b39c32c41195d".parse::<tauri::Url>().map_err(|e| e.to_string())?;
    let h = app.clone();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (h3, done2) = (app.clone(), done.clone());
    let b = WebviewWindowBuilder::new(&app, "login", WebviewUrl::External(url))
        .title("Вход в Яндекс Музыку")
        .inner_size(520.0, 760.0)
        .center()
        .devtools(!RELEASE)
        .on_navigation(move |u| {
            let Some(t) = token_from_url(u.as_str()) else { return true };
            if done.swap(true, Ordering::SeqCst) { return false; }
            let h2 = h.clone();
            tauri::async_runtime::spawn(async move { finish_login(h2, t).await; });
            false
        });
    #[cfg(all(target_os = "windows", feature = "qa-cdp"))]
    let b = b.additional_browser_args(QA_ARGS);
    let w = b.build().map_err(|e| e.to_string())?;
    // окно закрыли, не войдя, — экран входа возвращается к кнопке
    w.on_window_event(move |e| {
        if matches!(e, tauri::WindowEvent::Destroyed) && !done2.load(Ordering::SeqCst) {
            let _ = tauri::Emitter::emit(&h3, "pulse-login", serde_json::json!({ "ok": false, "closed": true }));
        }
    });
    Ok(())
}
#[cfg(desktop)]
async fn finish_login(app: tauri::AppHandle, t: String) {
    let a = app.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || token_set(a, t)).await.map(|r| r.is_ok()).unwrap_or(false);
    if !saved {
        // не сохранился — окно Пульса остаётся, человеку — понятное сообщение (без подробностей об ошибке)
        if let Some(w) = app.get_webview_window("login") { let _ = w.close(); }
        let _ = tauri::Emitter::emit(&app, "pulse-login", serde_json::json!({ "ok": false, "error": "Не удалось сохранить вход на этом компьютере. Попробуйте ещё раз" }));
        return;
    }
    RELOGIN.store(true, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("login") { let _ = w.close(); }
    if let Some(m) = app.get_webview_window("main") { let _ = m.destroy(); }
    let _ = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(300))).await;
    let mut ok = open_ui(app.clone()).await.is_ok();
    if !ok { let _ = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(700))).await; ok = open_ui(app.clone()).await.is_ok(); }
    RELOGIN.store(false, Ordering::SeqCst);
    if !ok { eprintln!("[pulse] вход: окно не открылось"); app.exit(0); }
}

#[cfg(desktop)]
#[tauri::command]
async fn open_ui(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("main") { let _ = w.show(); let _ = w.set_focus(); return Ok(()); }
    // токен — один раз в окно при открытии (как preload.js в Electron читал его из зашифрованного хранилища);
    // мост (pulse-bridge.js) забирает его и убирает из window
    // перенос из Electron (если ещё не был) — до открытия окна: окно сразу получает перенесённые данные
    { let a = app.clone(); let _ = tauri::async_runtime::spawn_blocking(move || migrate::auto(&a)).await; }
    let mig = migrate::window_script(&app);
    let (t, info) = token_get(&app);
    let tok = serde_json::to_string(&t).unwrap_or_else(|_| "\"\"".into());
    let info = serde_json::to_string(&info).unwrap_or_else(|_| "\"\"".into());
    let (x, y, w, h, max) = win_bounds(&app);
    let b = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .title("Пульс")
        .inner_size(w, h)
        .position(x, y)
        // 0.63 интерфейс масштабируется под окно (мост: масштаб страницы), поэтому окно может быть и маленьким
        .min_inner_size(480.0, 300.0)
        .initialization_script(format!("window.__PULSE_TOKEN__ = {tok}; window.__PULSE_TOKEN_INFO__ = {info}; {mig}"))
        // как hardenWindow в Electron-версии (security.js): окно Пульса никуда не уходит со своей страницы —
        // случайный переход (перетащенная картинка, ссылка) перезагрузил бы интерфейс. Ссылки наружу — в браузер.
        .on_navigation({ let h = app.clone(); move |u| nav_guard(&h, u) })
        // 0.44.1 инструменты разработчика в выпуске закрыты: правой кнопкой не открыть «Проверить элемент» (там видны код
        // и токен окна). Открываются только после пароля разработчика (dev_devtools — окно открывается заново с ними)
        .devtools(!RELEASE || DEVTOOLS.load(Ordering::SeqCst));
    #[cfg(target_os = "macos")]
    let b = b.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    // Windows: своя шапка, как в Electron (titleBarStyle hidden + кнопки поверх) — рамку убираем, кнопки рисует мост
    #[cfg(target_os = "windows")]
    let b = b.decorations(false).shadow(true);
    // только сборка для проверки в CI (cargo feature qa-cdp, в выпуск не входит): порт отладки для автоматического обхода
    #[cfg(all(target_os = "windows", feature = "qa-cdp"))]
    let b = b.additional_browser_args(QA_ARGS);
    let win = b.build().map_err(|e| e.to_string())?;
    // 24.12 масштаб под окно ставится здесь же, вместе с новым размером: раньше его меняла страница, на пару кадров позже, —
    // при разворачивании интерфейс успевал показаться в старом масштабе и «прыгал»
    { let w2 = win.clone(); win.on_window_event(move |e| { match e {
        tauri::WindowEvent::Resized(z) => { fit_resized(&w2, z.width as f64, z.height as f64, w2.scale_factor().unwrap_or(1.0)); }
        tauri::WindowEvent::ScaleFactorChanged { scale_factor, new_inner_size, .. } => { fit_apply(&w2, new_inner_size.width as f64, new_inner_size.height as f64, *scale_factor); }
        _ => {}
    } }); }
    #[cfg(target_os = "windows")] fit_first(&win);
    if max { let _ = win.maximize(); }
    // 0.63 сразу нужный масштаб, чтобы первый кадр не мигал обычным (мост дальше следит за размером окна сам; если масштаб
    // под окно выключен в настройках, мост вернёт 1)
    if !max { let z = (w / 1280.0).min(h / 800.0).clamp(0.2, 6.0); FIT_Z.store((z * 1000.0).round() as u32, Ordering::SeqCst); let _ = win.set_zoom(z); }
    // закрытие — запомнить размер и место (как window.json в Electron-версии)
    // 0.63 вместе с главным окном закрывается и мини-плеер (иначе программа осталась бы жить в одном маленьком окне)
    { let w2 = win.clone(); let a2 = app.clone(); win.on_window_event(move |e| { if matches!(e, tauri::WindowEvent::CloseRequested { .. }) { win_save(&a2, &w2); if let Some(m) = a2.get_webview_window("mini") { let _ = m.close(); } } }); }
    Ok(())
}

/// 24.12 масштаб интерфейса под размер окна: столько же помещается, сколько в окно 1280×800. FIT_Z — последний, в тысячных
#[cfg(desktop)] static FIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
#[cfg(desktop)] static FIT_Z: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// размер в логических точках → масштаб; None — свёрнутое окно (Windows называет размер вплоть до 0×0), ничего не менять
#[cfg(desktop)]
fn fit_zoom(w: f64, h: f64, on: bool) -> Option<f64> { if w < 400.0 || h < 240.0 { return None; } Some(if on { ((w / 1280.0).min(h / 800.0).clamp(0.2, 6.0) * 1000.0).round() / 1000.0 } else { 1.0 }) }
#[cfg(desktop)]
fn fit_apply(win: &tauri::WebviewWindow, w: f64, h: f64, sf: f64) -> f64 {
    let last = FIT_Z.load(Ordering::SeqCst) as f64 / 1000.0;
    let Some(z) = fit_zoom(w / sf, h / sf, FIT.load(Ordering::SeqCst)) else { return last };
    if (z - last).abs() < 0.004 { return last; }
    FIT_Z.store((z * 1000.0).round() as u32, Ordering::SeqCst); let _ = win.set_zoom(z); let _ = win.eval(format!("window.__pulseFit&&window.__pulseFit({z})")); z
}
/// Mac: окно тянут — размер приходит десятки раз в секунду, а каждый новый масштаб заставляет страницу целиком перерисоваться.
/// Крупный скачок (весь экран) — сразу, мелкие шаги — один раз, когда размер встал
#[cfg(target_os = "macos")]
fn fit_resized(win: &tauri::WebviewWindow, w: f64, h: f64, sf: f64) {
    static GEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let my = GEN.fetch_add(1, Ordering::SeqCst) + 1; let last = FIT_Z.load(Ordering::SeqCst) as f64 / 1000.0;
    let Some(z) = fit_zoom(w / sf, h / sf, FIT.load(Ordering::SeqCst)) else { return };
    if (z - last).abs() > 0.08 { fit_apply(win, w, h, sf); return; }
    let win = win.clone(); std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(110)); if GEN.load(Ordering::SeqCst) == my { fit_apply(&win, w, h, sf); } });
}
#[cfg(all(desktop, not(target_os = "macos")))]
fn fit_resized(win: &tauri::WebviewWindow, w: f64, h: f64, sf: f64) { fit_apply(win, w, h, sf); }
/// Windows: размер и масштаб страницы меняются одним действием. Иначе окно сперва растягивается со старым масштабом, а новый
/// приходит через несколько кадров — при «развернуть» и «в окно» интерфейс прыгал. Наш обработчик размера окна стоит первым,
/// до обработчика WebView2, который ставит только размер.
#[cfg(target_os = "windows")]
fn fit_first(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    type Set = Box<dyn Fn(i32, i32, f64) -> bool>;
    unsafe extern "system" fn on_msg(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, data: usize) -> LRESULT {
        // WM_SIZE, кроме свёрнутого окна (1)
        if m == 0x0005 && wp != 1 && data != 0 {
            let (w, hh) = ((lp & 0xffff) as i32, ((lp >> 16) & 0xffff) as i32);
            let sf = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(h) as f64 / 96.0;
            if sf > 0.0 { if let Some(z) = fit_zoom(w as f64 / sf, hh as f64 / sf, FIT.load(Ordering::SeqCst)) {
                let last = FIT_Z.load(Ordering::SeqCst) as f64 / 1000.0;
                if (z - last).abs() >= 0.004 && (*(data as *const Set))(w, hh, z) { FIT_Z.store((z * 1000.0).round() as u32, Ordering::SeqCst); }
            } }
        }
        DefSubclassProc(h, m, wp, lp)
    }
    let Ok(hwnd) = win.hwnd() else { return };
    let hwnd = hwnd.0 as usize; let w2 = win.clone();
    let _ = win.with_webview(move |v| unsafe {
        let c = v.controller();
        let set: Set = Box::new(move |w, h, z| {
            let mut r = Default::default();
            if c.Bounds(&mut r).is_err() { return false; }
            r.left = 0; r.top = 0; r.right = w; r.bottom = h;
            if c.SetBoundsAndZoomFactor(r, z).is_err() { return false; }
            let _ = w2.eval(format!("window.__pulseFit&&window.__pulseFit({z})")); true
        });
        // обработчик живёт столько же, сколько окно
        SetWindowSubclass(hwnd as HWND, Some(on_msg), 0x50554c53, Box::into_raw(Box::new(set)) as usize);
    });
}
/// страница сообщает, включён ли «Масштаб под размер окна»; в ответ — нынешний масштаб
#[cfg(desktop)]
#[tauri::command]
fn fit_set(win: tauri::WebviewWindow, on: bool) -> f64 {
    FIT.store(on, Ordering::SeqCst); FIT_Z.store(0, Ordering::SeqCst);
    match (win.inner_size(), win.scale_factor()) { (Ok(z), Ok(sf)) => fit_apply(&win, z.width as f64, z.height as f64, sf), _ => 0.0 }
}
#[cfg(mobile)]
#[tauri::command]
fn fit_set(on: bool) -> Result<f64, String> { let _ = on; Err("на телефоне не нужно".into()) }

/// 0.63 мини-плеер: маленькое окно поверх остальных (mini.html — пульт к главному окну, само ничего не играет).
/// Без рамки, не в панели задач, у правого нижнего края экрана, на котором главное окно. Уже открыт — выходит вперёд.
#[cfg(mobile)]
#[tauri::command]
async fn mini_open(app: tauri::AppHandle) -> Result<(), String> { let _ = app; Err("На телефоне мини-плеер не нужен".into()) }
#[cfg(desktop)]
#[tauri::command]
async fn mini_open(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("mini") { let _ = w.show(); let _ = w.set_focus(); return Ok(()); }
    let (w, h) = (400.0_f64, 96.0_f64);
    let mut b = WebviewWindowBuilder::new(&app, "mini", WebviewUrl::App("mini.html".into()))
        .title("Пульс — мини-плеер")
        .inner_size(w, h)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true);
    if let Some(m) = app.get_webview_window("main").and_then(|m| m.current_monitor().ok().flatten()) {
        let sf = m.scale_factor(); let p = m.position(); let z = m.size();
        let x = p.x as f64 / sf + z.width as f64 / sf - w - 24.0;
        let y = p.y as f64 / sf + z.height as f64 / sf - h - 80.0;
        b = b.position(x.max(0.0), y.max(0.0));
    }
    b.build().map_err(|e| e.to_string())?;
    Ok(())
}

/// Размер и место окна (window.json: x, y, w, h, max — в точках экрана, как у Electron): прошлые — только если окно
/// хотя бы наполовину видно на одном из экранов; иначе — 1440×900 по центру основного экрана. Первый запуск —
/// размер из Electron-версии (её файл только читается).
#[cfg(desktop)]
fn win_bounds(app: &tauri::AppHandle) -> (f64, f64, f64, f64, bool) {
    let read = |p: PathBuf| -> Option<serde_json::Value> { std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()) };
    let st = read(data_dir(app).join("window.json")).or_else(|| migrate::electron_dir().and_then(|d| read(d.join("window.json")))).unwrap_or(serde_json::Value::Null);
    let mons: Vec<(f64, f64, f64, f64)> = app.available_monitors().unwrap_or_default().iter().map(|m| {
        let sf = m.scale_factor(); let p = m.position(); let z = m.size();
        (p.x as f64 / sf, p.y as f64 / sf, z.width as f64 / sf, z.height as f64 / sf)
    }).collect();
    let prim = app.primary_monitor().ok().flatten().map(|m| { let sf = m.scale_factor(); let p = m.position(); let z = m.size(); (p.x as f64 / sf, p.y as f64 / sf, z.width as f64 / sf, z.height as f64 / sf) })
        .or_else(|| mons.first().copied()).unwrap_or((0.0, 0.0, 1440.0, 900.0));
    let (w0, h0) = (1440f64.min(prim.2), 900f64.min(prim.3 - 40.0).max(680.0));
    let def = (prim.0 + (prim.2 - w0) / 2.0, prim.1 + (prim.3 - h0) / 2.0, w0, h0);
    let max = st["max"].as_bool().unwrap_or(false);
    let (Some(x), Some(y), Some(w), Some(h)) = (st["x"].as_f64(), st["y"].as_f64(), st["w"].as_f64(), st["h"].as_f64()) else { return (def.0, def.1, def.2, def.3, max) };
    if w < 200.0 || h < 200.0 { return (def.0, def.1, def.2, def.3, max); }
    let vis = |d: &(f64, f64, f64, f64)| ((x + w).min(d.0 + d.2) - x.max(d.0)).max(0.0) * ((y + h).min(d.1 + d.3) - y.max(d.1)).max(0.0);
    match mons.iter().max_by(|a, b| vis(a).total_cmp(&vis(b))) {
        Some(d) if vis(d) >= w * h * 0.5 && y >= d.1 - 8.0 => {
            let (w, h) = (w.min(d.2), h.min(d.3));
            (x.clamp(d.0, d.0 + d.2 - w), y.clamp(d.1, d.1 + d.3 - h), w, h, max)
        }
        _ => (def.0, def.1, def.2, def.3, max),
    }
}
#[cfg(desktop)]
fn win_save(app: &tauri::AppHandle, w: &tauri::WebviewWindow) {
    let sf = w.scale_factor().unwrap_or(1.0);
    let max = w.is_maximized().unwrap_or(false);
    if w.is_minimized().unwrap_or(false) { return; }
    let (Ok(p), Ok(z)) = (w.outer_position(), w.inner_size()) else { return };
    let d = data_dir(app);
    let _ = std::fs::create_dir_all(&d);
    let mut v = serde_json::json!({ "x": (p.x as f64 / sf).round(), "y": (p.y as f64 / sf).round(), "w": (z.width as f64 / sf).round(), "h": (z.height as f64 / sf).round(), "max": max });
    // развёрнутое окно: прежний обычный размер не теряем
    if max { if let Some(o) = std::fs::read_to_string(d.join("window.json")).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) { for k in ["x", "y", "w", "h"] { v[k] = o[k].clone(); } } }
    let _ = std::fs::write(d.join("window.json"), v.to_string());
}

const EXT_HOSTS: [&str; 10] = ["yandex.ru", "yandex.com", "github.com", "lrclib.net", "oqelon.github.io", "t.me", "wikipedia.org", "wikidata.org", "wikimedia.org", "musicbrainz.org"];
static NAV_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn nav_guard(app: &tauri::AppHandle, u: &tauri::Url) -> bool {
    let host = u.host_str().unwrap_or("");
    let own = matches!(u.scheme(), "about" | "data" | "blob")
        || (u.scheme() == "tauri" && host == "localhost")
        || (matches!(u.scheme(), "http" | "https") && host == "tauri.localhost");
    #[cfg(mobile)]
    {
        if own { MLOGIN.store(false, Ordering::SeqCst); return true; }
        if MLOGIN.load(Ordering::SeqCst) {
            if let Some(t) = token_from_url(u.as_str()) {
                MLOGIN.store(false, Ordering::SeqCst);
                let h = app.clone();
                tauri::async_runtime::spawn(async move { finish_login_mobile(h, t).await; });
                return false;
            }
            const LOGIN_HOSTS: [&str; 6] = ["yandex.ru", "yandex.com", "yandex.net", "ya.ru", "yandex.kz", "yandexcloud.net"];
            if u.scheme() == "https" && LOGIN_HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}"))) { return true; }
        }
    }
    if own { return true; }
    let ext = u.scheme() == "https" && EXT_HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}")));
    // в журнал — без ?query и #fragment: в них бывают токены и коды входа (0.61)
    let short: String = format!("{}://{}{}", u.scheme(), host, u.path()).chars().take(160).collect();
    eprintln!("[pulse] переход окна остановлен: {short}{}", if ext { " (открыт в браузере)" } else { "" });
    if let Ok(mut l) = NAV_LOG.lock() { l.push(format!("{} {short}{}", chrono_now(), if ext { " → в браузере" } else { "" })); let n = l.len(); if n > 40 { l.drain(..n - 40); } }
    if ext { use tauri_plugin_opener::OpenerExt; let _ = app.opener().open_url(u.as_str(), None::<&str>); }
    false
}
fn chrono_now() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("{:02}:{:02}:{:02} UTC", (s / 3600) % 24, (s / 60) % 60, s % 60)
}
// Запасной путь к API Яндекса: запрос делает сама программа (reqwest), ответ уходит в WebView строкой.
// Нужен, когда ответ через tauri-plugin-http пришёл нечитаемым (на Android большой ответ «Мне нравится»
// приходил так, что Любимое оставалось пустым). Только https и только адреса Яндекса — токен не уйдёт на чужой сайт.
#[derive(serde::Serialize)]
struct YaHttp { status: u16, body: String }
#[tauri::command]
async fn ya_http(url: String, method: String, headers: std::collections::HashMap<String, String>, body: Option<String>) -> Result<YaHttp, String> {
    let u = reqwest::Url::parse(&url).map_err(|e| e.to_string())?;
    let host = u.host_str().unwrap_or("").to_string();
    let ya = host.ends_with(".yandex.net") || host.ends_with(".yandex.ru") || host == "yandex.net" || host == "yandex.ru";
    if u.scheme() != "https" || !ya { return Err("не адрес Яндекса".into()); }
    let m = reqwest::Method::from_bytes(method.to_uppercase().as_bytes()).map_err(|e| e.to_string())?;
    let mut rq = reqwest::Client::new().request(m, u).timeout(std::time::Duration::from_secs(25));
    for (k, v) in headers.iter() { if k.eq_ignore_ascii_case("origin") || v.is_empty() { continue; } rq = rq.header(k.as_str(), v.as_str()); }
    if let Some(b) = body { rq = rq.body(b); }
    // текст ошибки reqwest — без заголовков, токена в нём нет
    let r = rq.send().await.map_err(|e| e.without_url().to_string())?;
    let status = r.status().as_u16();
    let body = r.text().await.map_err(|e| e.without_url().to_string())?;
    Ok(YaHttp { status, body })
}
// 12.12 Вылеты. В выпуске panic = "abort": любая паника Rust (движок звука, команда) закрывает программу сразу и молча.
// Перед этим записываем, где и что случилось, — при следующем запуске интерфейс кладёт это в «журнал звука».
// Адреса обрезаются до «?»: в подписанных ссылках на звук есть ключи.
fn crash_hook(file: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let p = info.payload();
        let msg = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default();
        let msg: String = msg.split_whitespace().map(|w| if w.contains("://") { w.split('?').next().unwrap_or("").to_string() } else { w.to_string() }).collect::<Vec<_>>().join(" ").chars().take(300).collect();
        let loc = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let th = std::thread::current().name().unwrap_or("?").to_string();
        if let Some(d) = file.parent() { let _ = std::fs::create_dir_all(d); }
        let _ = std::fs::write(&file, format!("{} · поток {} · {} · {}", chrono_now(), th, loc, msg));
        prev(info);
    }));
}
#[tauri::command(async)]
fn last_crash(app: tauri::AppHandle) -> Option<String> {
    let f = data_dir(&app).join("last-crash.txt");
    let t = std::fs::read_to_string(&f).ok()?;
    let _ = std::fs::remove_file(&f);
    Some(t)
}
#[tauri::command] fn lab_nav_log() -> Vec<String> { NAV_LOG.lock().map(|l| l.clone()).unwrap_or_default() }

// ——— этап 5: перенос данных из Electron (migrate.rs) ———
async fn reopen_ui(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(m) = app.get_webview_window("main") { let _ = m.destroy(); }
    let _ = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(300))).await;
    open_ui(app).await
}
#[tauri::command(async)] fn migrate_status(app: tauri::AppHandle) -> serde_json::Value { migrate::status(&app) }
#[tauri::command] fn migrate_applied(app: tauri::AppHandle, stamp: String, before: String, n: u64, bad: Vec<String>) -> Result<(), String> { migrate::applied(&app, stamp, before, n, bad) }
#[tauri::command] fn migrate_restored(app: tauri::AppHandle) -> Result<(), String> { migrate::restored(&app) }
/// «Перенести заново»: новая копия и чтение Electron, окно Пульса открывается заново и получает данные
#[tauri::command]
async fn migrate_rerun(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let a = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || migrate::prepare(&a)).await.map_err(|e| e.to_string())??;
    if app.get_webview_window("main").is_some() { reopen_ui(app).await?; }
    Ok(r)
}
/// «Вернуть, как было до переноса»
#[tauri::command]
async fn migrate_restore(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let a = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || migrate::restore(&a)).await.map_err(|e| e.to_string())??;
    reopen_ui(app).await?;
    Ok(r)
}
// аккаунт Пульса (друзья, чаты, Искра) — как social:get / social:set в Electron-версии (main.js)
const SOCIAL_URL: &str = "https://pulse-online.pulsmusic.workers.dev";
#[tauri::command(async)]
fn social_get(app: tauri::AppHandle) -> serde_json::Value {
    let mut v = migrate::social_read(&app);
    if !v.is_object() { v = serde_json::json!({}); }
    v["url"] = serde_json::json!(SOCIAL_URL);
    v
}
// 31.12 не в главном потоке: Связка ключей и DPAPI отвечают не сразу. Записи идут по одной — иначе две подряд затёрли бы друг друга
static SOCIAL_W: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[tauri::command(async)]
fn social_set(app: tauri::AppHandle, patch: serde_json::Value) -> Result<bool, String> {
    let _w = SOCIAL_W.lock().unwrap_or_else(|e| e.into_inner());
    let mut cur = migrate::social_try_read(&app)?;   // не прочиталось — не пишем: иначе затёрли бы ключ друзей
    if !cur.is_object() { cur = serde_json::json!({}); }
    for k in ["session", "key", "devId", "me", "old"] {
        if let Some(s) = patch.get(k).and_then(|x| x.as_str()) { if s.len() < 200_000 { cur[k] = serde_json::json!(s); } }
    }
    migrate::social_write(&app, &cur).map(|_| true)
}
/// 0.44.1 прежние ключи переписки этого компьютера — «Открыть старые сообщения» в чате
#[tauri::command(async)]
fn social_old(app: tauri::AppHandle) -> serde_json::Value { migrate::social_old(&app) }

// ——— «Своя музыка» (library.rs): библиотека, папки, просмотр, события окну ———
struct LibState { lib: library::Lib, path: PathBuf, cov: PathBuf, scanning: Option<(usize, usize, String)>, busy: bool, again: bool, sig: u64 }
static LIB: std::sync::Mutex<Option<LibState>> = std::sync::Mutex::new(None);
fn lib_emit(app: &tauri::AppHandle, k: &str, v: serde_json::Value) { let _ = tauri::Emitter::emit(app, "pulse-local", serde_json::json!({ "k": k, "v": v })); }
/// файлы и обложки библиотеки → адреса pulsefile://a/<id> и /c/<id>
fn lib_register(l: &library::Lib) {
    let vfs = l.v["vfs"].as_object().cloned().unwrap_or_default();
    for (id, p) in l.v["files"].as_object().into_iter().flatten() {
        let Some(p) = p.as_str() else { continue };
        let src = match vfs.get(p) {
            Some(v) => localfile::Src::Slice { src: PathBuf::from(v["src"].as_str().unwrap_or("")), off: v["off"].as_u64().unwrap_or(0), size: v["size"].as_u64().unwrap_or(0), wav: v["wav"].as_bool().unwrap_or(false), ext: p.rsplit('.').next().unwrap_or("").to_string() },
            None => localfile::Src::File(PathBuf::from(p)),
        };
        localfile::register(id, src);
    }
    for (id, p) in l.v["covers"].as_object().into_iter().flatten() { if let Some(p) = p.as_str() { localfile::register_cover(id, PathBuf::from(p)); } }
    for p in l.own_files() { localfile::register_cover(&library::fid(&p), PathBuf::from(&p)); }
}
/// подпись содержимого папок (сколько файлов, их даты и размеры) — пересмотр, только если что-то изменилось
fn lib_sig(roots: &[String]) -> u64 {
    let mut all = vec![]; for r in roots { library::walk(r, &mut all, 0); }
    let mut h: u64 = all.len() as u64;
    for e in &all { h = h.wrapping_mul(1_000_003).wrapping_add(e.s).wrapping_add(e.m as u64).wrapping_add(e.p.len() as u64); }
    h
}
/// Windows: уменьшенная копия обложки (на Mac это делает sips). Метка .try — на случай битой картинки: если программа на ней
/// закрылась, второй раз её не трогаем
#[cfg(any(windows, target_os = "android"))]
fn win_thumb(src: &std::path::Path, dst: &std::path::Path, px: u32) -> bool {
    let mark = dst.with_extension("try"); if mark.exists() { return false; }
    let _ = std::fs::write(&mark, b"");
    let ok = (|| -> Option<()> {
        let img = image::ImageReader::open(src).ok()?.with_guessed_format().ok()?.decode().ok()?;
        let small = img.thumbnail(px, px).to_rgb8(); let mut buf: Vec<u8> = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 86).encode_image(&small).ok()?;
        std::fs::write(dst, buf).ok()
    })().is_some();
    let _ = std::fs::remove_file(&mark); ok && dst.exists()
}
fn lib_start(app: &tauri::AppHandle) {
    let Ok(dd) = app.path().app_data_dir() else { return };
    let _ = std::fs::create_dir_all(&dd);
    let path = dd.join("local-library.json"); let cov = dd.join("local-covers");
    // первый запуск: библиотека, перенесённая из Electron (этап 5) — те же номера треков, обложки — из копии
    if !path.exists() {
        if let Ok(t) = std::fs::read_to_string(dd.join("electron-local-library.json")) {
            let mut t = t;
            if let Some(ed) = migrate::electron_dir() {
                let old = ed.join("local-covers").to_string_lossy().to_string();
                if dd.join("electron-local-covers").is_dir() && !cov.exists() { let _ = std::fs::rename(dd.join("electron-local-covers"), &cov); }
                let new = cov.to_string_lossy().to_string();
                // пути внутри JSON экранированы так же (в путях Mac нет символов, которые JSON экранирует)
                t = t.replace(&old, &new);
            }
            let _ = std::fs::write(&path, t);
        }
    }
    let lib = library::Lib::load(&path);
    lib_register(&lib);
    let roots = lib.roots();
    if let Ok(mut g) = LIB.lock() { *g = Some(LibState { lib, path, cov, scanning: None, busy: false, again: false, sig: 0 }); }
    lib_emit(app, "changed", serde_json::json!(0));
    // после запуска — тихо проверяем, не добавилось ли что-то; дальше — раз в минуту по подписи папок
    let h = app.clone();
    std::thread::Builder::new().name("pulse-library".into()).spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(2500));
        if !roots.is_empty() { lib_scan(&h); }
        loop {
            std::thread::sleep(std::time::Duration::from_secs(if cfg!(target_os = "android") { 900 } else { 60 }));   // телефон — реже: бережём заряд
            let (roots, sig) = match LIB.lock() { Ok(g) => match g.as_ref() { Some(s) => (s.lib.roots(), s.sig), None => continue }, Err(_) => continue };
            if roots.is_empty() { continue; }
            if lib_sig(&roots) != sig { lib_scan(&h); }
        }
    }).ok();
}
/// уменьшенная копия картинки в JPEG
fn lib_thumb(src: &std::path::Path, dst: &std::path::Path) -> bool {
    // «c_…» — полная обложка из формата, который окно не показывает (TIFF), остальное — маленькие копии для списков
    let px: u32 = if dst.file_name().map(|n| n.to_string_lossy().starts_with("c_")).unwrap_or(false) { 1600 } else { 400 };
    #[cfg(target_os = "macos")]
    { std::process::Command::new("/usr/bin/sips").args(["-Z", &px.to_string(), "-s", "format", "jpeg", "-s", "formatOptions", "86"]).arg(src).arg("--out").arg(dst).output().map(|o| o.status.success() && dst.exists()).unwrap_or(false) }
    #[cfg(any(windows, target_os = "android"))]
    { win_thumb(src, dst, px) }
    #[cfg(not(any(target_os = "macos", windows, target_os = "android")))]
    { let _ = (src, dst, px); false }
}
fn lib_scan(app: &tauri::AppHandle) {
    {
        let Ok(mut g) = LIB.lock() else { return }; let Some(s) = g.as_mut() else { return };
        if s.busy { s.again = true; return; }
        s.busy = true; s.scanning = Some((0, 0, String::new()));
    }
    lib_emit(app, "progress", serde_json::json!({ "done": 0, "total": 0, "name": "" }));
    loop {
        // копия данных — просмотр идёт без замка (окно в это время получает прежний список)
        let (mut lib, cov) = { let g = LIB.lock().unwrap(); let s = g.as_ref().unwrap(); (library::Lib { v: s.lib.v.clone() }, s.cov.clone()) };
        let roots = lib.roots();
        let a = app.clone(); let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let mut prog = |d: usize, t: usize, n: &str| {
            if let Ok(mut g) = LIB.lock() { if let Some(s) = g.as_mut() { s.scanning = Some((d, t, n.to_string())); } }
            if last.elapsed().as_millis() >= 400 { last = std::time::Instant::now(); lib_emit(&a, "progress", serde_json::json!({ "done": d, "total": t, "name": n })); }
        };
        let thumb = |src: &std::path::Path, dst: &std::path::Path| lib_thumb(src, dst);
        let log = |m: String| eprintln!("[pulse] {m}");
        let mut cx = library::Ctx { cov_dir: cov, progress: &mut prog, thumb: &thumb, log: &log };
        lib.scan(&mut cx);
        let sig = lib_sig(&roots);
        lib_register(&lib);
        let again = {
            let mut g = LIB.lock().unwrap(); let s = g.as_mut().unwrap();
            // пока шёл просмотр, папки могли поменять (добавили/убрали) — берём новый список папок и смотрим ещё раз
            let changed_roots = s.lib.roots() != roots;
            let (roots_now, hidden, own) = (s.lib.v["roots"].clone(), s.lib.v["hidden"].clone(), s.lib.v["own"].clone());
            s.lib.v = lib.v; s.lib.v["roots"] = roots_now; s.lib.v["hidden"] = hidden; s.lib.v["own"] = own; s.sig = sig;
            let _ = s.lib.save(&s.path);
            let ag = s.again || changed_roots; s.again = false;
            if !ag { s.busy = false; s.scanning = None; }
            ag
        };
        if !again { break; }
    }
    lib_emit(app, "progress", serde_json::Value::Null);
    lib_emit(app, "changed", serde_json::json!(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)));
}
fn lib_bg_scan(app: &tauri::AppHandle) { let h = app.clone(); std::thread::spawn(move || lib_scan(&h)); }
#[tauri::command(async)]
fn local_list() -> serde_json::Value {
    match LIB.lock() { Ok(g) => match g.as_ref() { Some(s) => s.lib.list(s.scanning.clone()), None => serde_json::json!({ "roots": [], "tracks": [], "scanning": null, "hidden": 0 }) }, Err(_) => serde_json::json!({ "roots": [], "tracks": [] }) }
}
fn lib_add(app: &tauri::AppHandle, paths: Vec<String>) -> usize {
    let n = { let Ok(mut g) = LIB.lock() else { return 0 }; let Some(s) = g.as_mut() else { return 0 }; let n = s.lib.add_roots(&paths); if n > 0 { let _ = s.lib.save(&s.path); } n };
    if n > 0 { lib_bg_scan(app); }
    n
}
#[cfg(mobile)]
#[tauri::command]
async fn local_pick(app: tauri::AppHandle) -> usize { let _ = app; 0 }
#[cfg(desktop)]
#[tauri::command]
async fn local_pick(app: tauri::AppHandle) -> usize {
    let Some(list) = app.dialog().file().set_title("Папка с музыкой").blocking_pick_folders() else { return 0 };
    let paths: Vec<String> = list.into_iter().filter_map(|f| f.into_path().ok()).map(|p| p.to_string_lossy().to_string()).collect();
    lib_add(&app, paths)
}
#[cfg(mobile)]
#[tauri::command]
async fn local_pick_files(app: tauri::AppHandle) -> usize { let _ = app; 0 }
#[cfg(desktop)]
#[tauri::command]
async fn local_pick_files(app: tauri::AppHandle) -> usize {
    let mut ext: Vec<&str> = AUDIO_EXT.to_vec(); ext.push("cue");
    let Some(list) = app.dialog().file().set_title("Файлы с музыкой").add_filter("Музыка", &ext).blocking_pick_files() else { return 0 };
    let paths: Vec<String> = list.into_iter().take(500).filter_map(|f| f.into_path().ok()).map(|p| p.to_string_lossy().to_string()).collect();
    lib_add(&app, paths)
}
#[tauri::command(async)]
fn local_add(app: tauri::AppHandle, paths: Vec<String>) -> usize { lib_add(&app, paths.into_iter().take(200).collect()) }
#[tauri::command(async)]
fn local_remove(app: tauri::AppHandle, root: String) -> bool {
    let ch = { let Ok(mut g) = LIB.lock() else { return false }; let Some(s) = g.as_mut() else { return false }; let c = s.lib.remove_root(&root); if c { let _ = s.lib.save(&s.path); } c };
    if ch { lib_bg_scan(&app); }
    true
}
#[tauri::command]
fn local_rescan(app: tauri::AppHandle) -> bool { lib_bg_scan(&app); true }
#[tauri::command(async)]
fn local_hide(app: tauri::AppHandle, ids: Vec<String>) -> usize {
    let n = { let Ok(mut g) = LIB.lock() else { return 0 }; let Some(s) = g.as_mut() else { return 0 }; let n = s.lib.hide(&ids); if n > 0 { let _ = s.lib.save(&s.path); } n };
    if n > 0 { lib_emit(&app, "changed", serde_json::json!(1)); }
    n
}
#[tauri::command(async)]
fn local_unhide(app: tauri::AppHandle) -> usize {
    let n = { let Ok(mut g) = LIB.lock() else { return 0 }; let Some(s) = g.as_mut() else { return 0 }; let n = s.lib.v["hidden"].as_array().map(|a| a.len()).unwrap_or(0); s.lib.v["hidden"] = serde_json::json!([]); let _ = s.lib.save(&s.path); n };
    if n > 0 { lib_bg_scan(&app); }
    n
}
/// 24.12 своя обложка альбома: data — картинка в base64, folder — положить её и в папку с музыкой
#[tauri::command(async)]
fn local_cover_set(app: tauri::AppHandle, id: String, side: String, data: String, folder: bool) -> Result<bool, String> {
    let bytes = art::b64(data.as_bytes()); if bytes.len() > 40 << 20 { return Err("картинка слишком большая".into()); }
    let res = { let mut g = LIB.lock().map_err(|_| "библиотека занята")?; let s = g.as_mut().ok_or("библиотека ещё не открыта")?; let cov = s.cov.clone(); let r = s.lib.own_set(&id, &side, &bytes, &cov, folder, &lib_thumb); lib_register(&s.lib); let _ = s.lib.save(&s.path); r };
    lib_emit(&app, "changed", serde_json::json!(1)); if folder { lib_bg_scan(&app); }
    res.map(|_| true)
}
#[tauri::command(async)]
fn local_cover_reset(app: tauri::AppHandle, id: String, side: String) -> bool {
    let f = { let Ok(mut g) = LIB.lock() else { return false }; let Some(s) = g.as_mut() else { return false }; let f = s.lib.own_reset(&id, &side); let _ = s.lib.save(&s.path); f };
    lib_emit(&app, "changed", serde_json::json!(1)); if f { lib_bg_scan(&app); }
    true
}
/// картинка, которую перетащили на альбом (Windows отдаёт окну только путь): сам файл в base64, и только если это картинка
#[tauri::command(async)]
fn local_pic_read(path: String) -> Result<String, String> {
    let p = std::path::Path::new(&path); if std::fs::metadata(p).map(|m| !m.is_file() || m.len() > 40 << 20).unwrap_or(true) { return Err("файл не открылся".into()); }
    let d = std::fs::read(p).map_err(|e| e.to_string())?; if art::sniff(&d).is_none() { return Err("это не картинка".into()); }
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(d.len() / 3 * 4 + 4);
    for c in d.chunks(3) { let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; for i in 0..4 { o.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' }); } }
    Ok(o)
}
#[tauri::command(async)]
fn local_reveal(id: String) -> bool {
    let p = LIB.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.lib.path_of(&id)));
    let Some(p) = p else { return false };
    #[cfg(target_os = "macos")] { let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(&p).spawn(); }
    #[cfg(target_os = "windows")] { let _ = std::process::Command::new("explorer").arg(format!("/select,{p}")).spawn(); }
    true
}

// ——— DSD (dsd.rs): сведения о файле и «Сохранить как FLAC/WAV» (PCM 24 бит) ———
fn dsd_open(id: &str) -> Result<dsd::Reader, String> {
    let src = localfile::get(id).ok_or("файл больше не в списке")?;
    let o = localfile::Opened::open(&src).map_err(|e| e.to_string())?;
    dsd::Reader::open(Box::new(localfile::Reader::new(o)))
}
#[tauri::command(async)]
fn dsd_info(id: String) -> Result<serde_json::Value, String> {
    let r = dsd_open(&id)?; let i = &r.info;
    Ok(serde_json::json!({ "kind": i.kind, "grade": i.grade(), "fs": i.fs, "channels": i.channels, "duration": i.duration(), "outRate": i.out_rate }))
}
/// APE и WavPack: формат и длительность (лаборатория)
#[tauri::command(async)]
fn pack_info(id: String) -> Result<serde_json::Value, String> {
    let src = localfile::get(&id).ok_or("файл больше не в списке")?;
    let o = localfile::Opened::open(&src).map_err(|e| e.to_string())?;
    let r = apewv::Reader::open(Box::new(localfile::Reader::new(o)))?;
    let i = &r.info;
    Ok(serde_json::json!({ "kind": i.codec, "rate": i.rate, "bits": i.bits, "float": i.float, "channels": i.channels, "duration": i.duration(), "lossy": i.lossy, "level": i.level }))
}
#[cfg(mobile)]
#[tauri::command]
async fn dsd_convert(app: tauri::AppHandle, id: String, fmt: String) -> Result<Option<String>, String> { let _ = (app, id, fmt); Err("На телефоне перевод DSD недоступен".into()) }
#[cfg(desktop)]
#[tauri::command]
async fn dsd_convert(app: tauri::AppHandle, id: String, fmt: String) -> Result<Option<String>, String> {
    let fmt = if fmt == "wav" { "wav" } else { "flac" };
    let name = match localfile::get(&id) { Some(localfile::Src::File(p)) => p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "DSD".into()), _ => "DSD".into() };
    let Some(fp) = app.dialog().file().set_title(if fmt == "wav" { "Сохранить как WAV (24 бит)" } else { "Сохранить как FLAC (24 бит)" }).set_file_name(format!("{name}.{fmt}")).add_filter(fmt.to_uppercase(), &[fmt]).blocking_save_file() else { return Ok(None) };
    let out = fp.into_path().map_err(|e| e.to_string())?;
    let (a, o2, id2) = (app.clone(), out.clone(), id.clone());
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let mut r = dsd_open(&id2)?;
        let tmp = o2.with_extension(format!("{fmt}.part"));
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp).map_err(|e| e.to_string())?);
        let mut last = 0.0f64;
        let mut prog = |p: f64| { if p - last >= 0.01 || p >= 1.0 { last = p; let _ = tauri::Emitter::emit(&a, "pulse-dsd", serde_json::json!({ "id": id2, "p": p.min(1.0) })); } };
        let res = if fmt == "wav" { dsd::to_wav(&mut r, &mut f, &mut prog) } else { dsd::to_flac(&mut r, &mut f, &mut prog) };
        drop(f);
        match res { Ok(_) => std::fs::rename(&tmp, &o2).map_err(|e| e.to_string()), Err(e) => { let _ = std::fs::remove_file(&tmp); Err(e) } }
    }).await.map_err(|e| e.to_string())??;
    Ok(Some(out.display().to_string()))
}

// ——— PULSE Audio Engine: команды окна (см. engine.rs) ———
fn eng() -> Result<&'static engine::Engine, String> { engine::get().ok_or_else(|| "движок не запущен".to_string()) }
#[tauri::command] fn engine_create() -> Result<u32, String> { Ok(eng()?.create()) }
/// 22.12 интерфейс открылся заново (обновление «по воздуху»): голос v продолжает играть, забытые прежней страницей — убираются
#[tauri::command] fn engine_keep(v: u32) -> Result<serde_json::Value, String> { Ok(eng()?.keep(v)) }
#[tauri::command] fn engine_drop(v: u32) -> Result<(), String> { eng()?.drop_voice(v); Ok(()) }
#[tauri::command] fn engine_open(v: u32, url: String, start: f64) -> Result<(), String> { eng()?.open(v, url, start); Ok(()) }
#[tauri::command] fn engine_play(v: u32) -> Result<(), String> { eng()?.play(v); Ok(()) }
#[tauri::command] fn engine_pause(v: u32) -> Result<(), String> { eng()?.pause(v); Ok(()) }
#[tauri::command] fn engine_seek(v: u32, t: f64) -> Result<(), String> { eng()?.seek(v, t); Ok(()) }
#[tauri::command] fn engine_volume(v: u32, x: f32) -> Result<(), String> { eng()?.volume(v, x); Ok(()) }
#[tauri::command] fn engine_rate(v: u32, r: f32) -> Result<(), String> { eng()?.rate(v, r); Ok(()) }
/// 20.12 соседи текущего трека по очереди окна: движок сам переходит к ним по концу трека и по кнопкам шторки
/// 21.12 и очередь вперёд (ahead: элементы после следующего, ссылки движок берёт сам), токен и качество звука для этого
#[tauri::command] fn engine_neighbors(v: u32, cur: Option<engine::NbItem>, next: Option<engine::NbItem>, prev: Option<engine::NbItem>, ahead: Option<Vec<engine::NbItem>>, tok: Option<String>, q: Option<String>, st: Option<String>) -> Result<(), String> {
    let auth = tok.map(|t| (t, q.unwrap_or_default()));
    eng()?.queue(v, cur, next, prev, ahead.unwrap_or_default(), auth, st.unwrap_or_default()); Ok(())
}
/// 21.12 имя этого компьютера для «играет на другом устройстве»: Windows — имя компьютера (как в «Параметры → Система»),
/// macOS — «Имя компьютера» из «Общего доступа» (например «MacBook Pro — Иван»), Linux — имя узла
// 23.12 значок программы на выбор: на Android его меняет плагин (pulse-mobile, команда appicon)
#[cfg(desktop)]
#[tauri::command(async)] fn appicon_get(app: tauri::AppHandle) -> String { appicon::get(&data_dir(&app)) }
#[cfg(desktop)]
#[tauri::command(async)] fn appicon_set(app: tauri::AppHandle, id: String) -> Result<serde_json::Value, String> { let d = data_dir(&app); appicon::set(&app, &d, &id) }
#[cfg(mobile)]
#[tauri::command] fn appicon_get() -> String { String::new() }
#[cfg(mobile)]
#[tauri::command] fn appicon_set(id: String) -> Result<serde_json::Value, String> { let _ = id; Err("на телефоне значок меняет плагин".into()) }
// 31.12 (async) — не в главном потоке: там же окно, и на Mac оно замирало, пока отвечает scutil
#[tauri::command(async)] fn device_name() -> String {
    #[cfg(target_os = "macos")] {
        if let Ok(o) = std::process::Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]).output() {
            let n = String::from_utf8_lossy(&o.stdout).trim().to_string(); if !n.is_empty() { return n; }
        }
    }
    #[cfg(target_os = "windows")] { if let Ok(n) = std::env::var("COMPUTERNAME") { if !n.trim().is_empty() { return n.trim().to_string(); } } }
    #[cfg(target_os = "linux")] { if let Ok(n) = std::fs::read_to_string("/etc/hostname") { if !n.trim().is_empty() { return n.trim().to_string(); } } }
    String::new()
}
#[tauri::command] fn engine_diag(since: u64) -> Result<serde_json::Value, String> { Ok(eng()?.diag(since)) }
#[tauri::command] fn engine_state(v: u32) -> Result<Option<engine::VoiceState>, String> { Ok(eng()?.state(v)) }
#[tauri::command] fn engine_eq(on: bool, g: Vec<f32>, pre: f32, lim: bool) -> Result<(), String> { eng()?.set_eq(on, g, pre, lim); Ok(()) }
// 0.44 сигнал для визуализаторов (~30 раз в секунду) — сырыми байтами (f32, little-endian), а не JSON-массивом из 2048
// чисел; и не в главном потоке (там же окно). В интерфейсе — new Float32Array(ответ), см. engineAudio.js tap()
// 25.12 песни без интернета (offline.rs)
#[tauri::command(async)] fn off_list() -> serde_json::Value { offline::list() }
#[tauri::command(async)] fn off_del(ids: Vec<String>) -> Result<(), String> { offline::del(&ids) }
#[tauri::command(async)] fn off_stop() { offline::stop(); }
#[tauri::command(async)] fn off_touch(id: String) { offline::touch(&id); }
#[tauri::command(async)] fn off_pin(ids: Vec<String>, on: bool) -> Result<(), String> { offline::pin(&ids, on) }
#[tauri::command(async)] fn off_cfg(limit: f64, q: String) -> Result<Vec<String>, String> { offline::cfg(limit.max(0.0) as u64, q) }
#[tauri::command] async fn off_save(app: tauri::AppHandle, id: String, url: String, cover: Option<String>, pin: bool, q: String, meta: serde_json::Value) -> Result<offline::Item, String> {
    use tauri::Emitter; let i2 = id.clone(); offline::save(&id, &url, cover, pin, q, meta, move |f| { if pin { let _ = app.emit("pulse-offline", (i2.clone(), f)); } }).await
}
#[tauri::command(async)] fn engine_levels() -> Result<[f32; 4], String> { Ok(eng()?.levels()) }
#[tauri::command(async)] fn engine_tap(n: usize) -> Result<tauri::ipc::Response, String> { let v = eng()?.tap(n); let mut b = Vec::with_capacity(v.len() * 4); for x in v { b.extend_from_slice(&x.to_le_bytes()); } Ok(tauri::ipc::Response::new(b)) }
#[tauri::command] fn engine_stats() -> Result<serde_json::Value, String> { Ok(eng()?.stats()) }
#[tauri::command] fn engine_info() -> Result<serde_json::Value, String> { let e = eng()?; Ok(serde_json::json!({ "rate": e.out_rate(), "device": e.device_now(), "want": e.device_want(), "err": e.device_err() })) }
/// 0.44.1 устройства вывода с форматом и занятостью (вкладка «Звук» → «Профессиональный вывод»)
#[tauri::command(async)] fn engine_devices_info() -> Vec<serde_json::Value> { engine::devices_info() }
#[tauri::command(async)] fn engine_devices() -> Vec<String> { engine::devices() }   // перебор устройств вывода бывает долгим — не в главном потоке
#[tauri::command] fn engine_set_device(name: String) -> Result<(), String> { eng()?.set_device(name); Ok(()) }

// ——— обновления по воздуху (updater.rs), тот же формат ответов, что у upd:* в Electron-версии
#[tauri::command]
async fn upd_check(app: tauri::AppHandle) -> serde_json::Value {
    let cur = app.package_info().version.to_string();
    match updater::check(cur.clone()).await { Ok(v) => serde_json::json!({ "ok": true, "v": v }), Err(e) => serde_json::json!({ "ok": false, "error": e, "current": cur }) }
}
fn upd_progress(app: &tauri::AppHandle) -> impl Fn(f64, &str) + Send + Sync + 'static {
    let a = app.clone();
    move |f: f64, label: &str| { let _ = tauri::Emitter::emit(&a, "pulse-upd", serde_json::json!({ "f": f, "label": label })); }
}
#[tauri::command]
async fn upd_prepare(app: tauri::AppHandle) -> serde_json::Value {
    match updater::prepare(app.package_info().version.to_string(), upd_progress(&app)).await { Ok(v) => serde_json::json!({ "ok": true, "v": v }), Err(e) => serde_json::json!({ "ok": false, "error": e }) }
}
#[tauri::command]
async fn upd_install(app: tauri::AppHandle) -> serde_json::Value {
    let p = upd_progress(&app);
    match updater::prepare(app.package_info().version.to_string(), upd_progress(&app)).await {
        Ok(v) => { p(1.0, if v["admin"] == true { "Перезапуск — macOS попросит пароль, чтобы заменить программу" } else { "Перезапускаю" }); serde_json::json!({ "ok": true, "v": v }) }
        Err(e) => serde_json::json!({ "ok": false, "error": e }),
    }
}
/// async: на Android установщик вызывается через модуль Kotlin — не из главного потока, иначе он ждал бы сам себя
#[tauri::command] async fn upd_restart(app: tauri::AppHandle) -> serde_json::Value { updater::restart(&app) }
/// интерфейс открылся и работает — обновление «по воздуху» прошло испытание (ota.rs)
// 23.12 «живая» тестовая сборка (live.rs); в выпуске и на телефоне — пустые ответы
#[cfg(desktop)]
#[tauri::command(async)] fn live_go(app: tauri::AppHandle) -> serde_json::Value { live::go(&app, false) }
#[cfg(desktop)]
#[tauri::command] fn live_ok() -> serde_json::Value { live::ok() }
#[cfg(desktop)]
#[tauri::command] fn live_seen() { live::seen() }
#[cfg(mobile)]
#[tauri::command] fn live_go() -> serde_json::Value { serde_json::Value::Null }
#[cfg(mobile)]
#[tauri::command] fn live_ok() -> serde_json::Value { serde_json::Value::Null }
#[cfg(mobile)]
#[tauri::command] fn live_seen() {}
#[tauri::command] fn ota_ok() -> serde_json::Value { ota::confirm() }
#[tauri::command] fn upd_ready() -> serde_json::Value { updater::ready() }
/// лаборатория: тестовый канал обновлений (адрес тестовой ленты или null — обычный канал)
#[tauri::command] fn upd_test_feed(url: Option<String>) -> Result<serde_json::Value, String> {
    updater::set_test_feed(url)?;
    Ok(serde_json::json!({ "feed": updater::test_feed(), "build": updater::build_no() }))
}

// ——— запись CD и «WAV для CD» (cd.rs): перенос burn.js, cdwav.js, local:piece
fn data_dir(app: &tauri::AppHandle) -> PathBuf { app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("pulse-tauri")) }
#[tauri::command]
async fn cd_piece(file: String, s: f64, e: f64) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || cd::piece(&file, s, e)).await.map_err(|e| e.to_string())?.map(tauri::ipc::Response::new)
}
#[tauri::command] async fn cd_drives() -> serde_json::Value { tauri::async_runtime::spawn_blocking(cd::drives).await.unwrap_or_else(|e| serde_json::json!({ "ok": false, "err": e.to_string() })) }
#[tauri::command(async)] fn cd_begin(n: u32) -> serde_json::Value { cd::begin(n) }
fn raw_body<'a>(r: &'a tauri::ipc::Request<'_>) -> &'a [u8] { match r.body() { tauri::ipc::InvokeBody::Raw(b) => b, _ => &[] } }
fn hdr(r: &tauri::ipc::Request<'_>, k: &str) -> String { r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string() }
// куски звука для записи — запись на диск не в главном потоке (асинхронная команда с Request обязана возвращать Result)
#[tauri::command]
async fn cd_put(request: tauri::ipc::Request<'_>) -> Result<serde_json::Value, String> {
    Ok(cd::put(&hdr(&request, "x-id"), hdr(&request, "x-i").parse().unwrap_or(0), raw_body(&request), hdr(&request, "x-mode").parse().unwrap_or(0)))
}
#[tauri::command]
async fn cd_burn(app: tauri::AppHandle, id: String, o: serde_json::Value) -> serde_json::Value {
    tauri::async_runtime::spawn_blocking(move || cd::burn(&id, &o, &|v| { let _ = tauri::Emitter::emit(&app, "pulse-cd", v); })).await.unwrap_or_else(|e| serde_json::json!({ "ok": false, "err": e.to_string() }))
}
#[tauri::command] async fn cd_eject(d: String) -> bool { tauri::async_runtime::spawn_blocking(move || cd::eject(&d)).await.unwrap_or(false) }
#[tauri::command] fn cd_cancel() -> bool { cd::cancel() }
fn adhoc(paths: Vec<String>) -> serde_json::Value {
    let (mut ok, mut bad) = (Vec::new(), Vec::new());
    for p in paths.into_iter().take(2000) {
        let v = library::adhoc_one(&p);
        if let Some(f) = v["file"].as_str() { localfile::register(f, localfile::Src::File(PathBuf::from(&p))); ok.push(v); } else { bad.push(v); }
    }
    serde_json::json!({ "ok": ok, "bad": bad })
}
const CDW_EXT: &[&str] = &["flac", "mp3", "m4a", "mp4", "aac", "ogg", "oga", "opus", "wav", "ape", "wv", "aiff", "aif", "aifc", "webm", "dsf", "dff"];   // 0.44.1 без WMA: его не разжимает ни движок, ни окно
#[cfg(mobile)]
#[tauri::command]
async fn cdw_pick_files(app: tauri::AppHandle) -> serde_json::Value { let _ = app; serde_json::Value::Null }
#[cfg(desktop)]
#[tauri::command]
async fn cdw_pick_files(app: tauri::AppHandle) -> serde_json::Value {
    let Some(list) = app.dialog().file().set_title("Аудиофайлы").add_filter("Аудио", CDW_EXT).blocking_pick_files() else { return serde_json::Value::Null };
    let paths: Vec<String> = list.into_iter().filter_map(|f| f.into_path().ok()).map(|p| p.to_string_lossy().to_string()).collect();
    tauri::async_runtime::spawn_blocking(move || adhoc(paths)).await.unwrap_or(serde_json::Value::Null)
}
#[cfg(mobile)]
#[tauri::command]
async fn cdw_pick_folder(app: tauri::AppHandle) -> serde_json::Value { let _ = app; serde_json::Value::Null }
#[cfg(desktop)]
#[tauri::command]
async fn cdw_pick_folder(app: tauri::AppHandle) -> serde_json::Value {
    let Some(d) = app.dialog().file().set_title("Папка с музыкой").blocking_pick_folder().and_then(|f| f.into_path().ok()) else { return serde_json::Value::Null };
    let root = d.to_string_lossy().to_string();
    tauri::async_runtime::spawn_blocking(move || { let mut v = adhoc(library::folder_audio(&root)); v["folder"] = serde_json::json!(root); v }).await.unwrap_or(serde_json::Value::Null)
}
#[tauri::command]
async fn cdw_add_paths(paths: Vec<String>) -> serde_json::Value { tauri::async_runtime::spawn_blocking(move || adhoc(paths)).await.unwrap_or(serde_json::Value::Null) }
#[cfg(mobile)]
#[tauri::command]
async fn cdw_pick_out(app: tauri::AppHandle, cur: Option<String>) -> Option<String> { let _ = (app, cur); None }
#[cfg(desktop)]
#[tauri::command]
async fn cdw_pick_out(app: tauri::AppHandle, cur: Option<String>) -> Option<String> {
    let mut d = app.dialog().file().set_title("Куда сохранить WAV").set_can_create_directories(true);
    if let Some(c) = cur.filter(|c| !c.is_empty()) { d = d.set_directory(c); }
    let p = d.blocking_pick_folder().and_then(|f| f.into_path().ok())?;
    cd::clean_parts(&p);
    Some(p.to_string_lossy().to_string())
}
#[tauri::command(async)] fn cdw_open(dir: String, name: String, mode: Option<String>) -> serde_json::Value { cd::wav_open(&dir, &name, mode.as_deref().unwrap_or("number")) }
#[tauri::command] async fn cdw_write(request: tauri::ipc::Request<'_>) -> Result<serde_json::Value, String> { Ok(cd::wav_write(&hdr(&request, "x-id"), raw_body(&request))) }
#[tauri::command(async)] fn cdw_finish(id: String, n: u64) -> serde_json::Value { cd::wav_finish(&id, n) }
#[tauri::command] fn cdw_abort(id: String) -> bool { cd::wav_abort(&id) }
#[tauri::command(async)]
fn cdw_reveal(p: String) -> bool {
    let pb = PathBuf::from(&p);
    if !pb.is_absolute() { return false; }
    #[cfg(target_os = "macos")] { let mut c = std::process::Command::new("/usr/bin/open"); if p.to_lowercase().ends_with(".wav") { c.arg("-R"); } let _ = c.arg(&pb).spawn(); }
    #[cfg(target_os = "windows")] { let _ = if p.to_lowercase().ends_with(".wav") { std::process::Command::new("explorer").arg(format!("/select,{p}")).spawn() } else { std::process::Command::new("explorer").arg(&pb).spawn() }; }
    true
}

// ——— Discord, «Сейчас онлайн», режим разработчика, сведения о компьютере (extras.rs)
#[tauri::command] fn discord_enable(v: bool) -> String { extras::discord_enable(v) }
#[tauri::command] fn discord_set(t: serde_json::Value) -> String { extras::discord_set(t) }
#[tauri::command] fn discord_state() -> String { extras::discord_state() }
#[tauri::command] async fn online_get() -> serde_json::Value { extras::online_count().await }
#[tauri::command] async fn dev_unlock(pw: String) -> serde_json::Value { tauri::async_runtime::spawn_blocking(move || extras::dev_unlock(&pw)).await.unwrap_or_else(|_| serde_json::json!({ "ok": false })) }
/// окно Пульса с инструментами разработчика (в выпуске — только после пароля разработчика)
static DEVTOOLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[tauri::command]
async fn dev_devtools(app: tauri::AppHandle, window: tauri::WebviewWindow) -> serde_json::Value {
    if !extras::dev_ok() { return serde_json::json!({ "ok": false }); }
    if !RELEASE || DEVTOOLS.load(Ordering::SeqCst) || window.label() != "main" { window.open_devtools(); return serde_json::json!({ "ok": true }); }
    // выпуск: окно создано без инструментов — открываем его заново уже с ними
    DEVTOOLS.store(true, Ordering::SeqCst);
    let h = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(m) = h.get_webview_window("main") { let _ = m.destroy(); }
        let _ = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(300))).await;
        if open_ui(h.clone()).await.is_ok() { if let Some(m) = h.get_webview_window("main") { m.open_devtools(); } }
    });
    serde_json::json!({ "ok": true, "reopen": true })
}
#[tauri::command] async fn perf_info(app: tauri::AppHandle) -> serde_json::Value { let d = data_dir(&app); tauri::async_runtime::spawn_blocking(move || extras::perf(&d)).await.unwrap_or(serde_json::Value::Null) }
#[tauri::command(async)] fn perf_slow(app: tauri::AppHandle, v: bool) -> bool { extras::perf_slow(&data_dir(&app), v); true }
#[tauri::command(async)] fn perf_unsafe(app: tauri::AppHandle) -> bool { extras::perf_unsafe(&data_dir(&app)); true }
#[tauri::command] fn perf_relaunch(app: tauri::AppHandle) { app.restart(); }
#[tauri::command] async fn audio_cors(url: String) -> bool { extras::audio_cors(&url).await }
#[tauri::command]
fn app_version(app: tauri::AppHandle) -> serde_json::Value {
    let b = updater::build_no();
    #[cfg(target_os = "android")]
    { let sh = app.package_info().version.to_string(); return serde_json::json!({ "version": ota::version(&sh), "shell": sh, "engine": "tauri", "tauri": tauri::VERSION, "electron": "", "packaged": true }); }
    #[allow(unreachable_code)]
    serde_json::json!({ "version": if b > 0 { format!("{} (Tauri, тест №{b})", app.package_info().version) } else { app.package_info().version.to_string() }, "engine": "tauri", "tauri": tauri::VERSION, "electron": "", "packaged": true })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let b = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_opener::init());
    #[cfg(desktop)]
    let b = b.on_page_load(|w, p| { if matches!(p.event(), tauri::webview::PageLoadEvent::Started) { if let Some(x) = w.app_handle().get_webview_window(w.label()) { appicon::window(&x, &data_dir(w.app_handle())); } } });
    // Android: музыка в фоне, плеер в шторке, отступы экрана, установка обновления (plugins/pulse-mobile)
    #[cfg(target_os = "android")]
    let b = b.plugin(tauri_plugin_pulse_mobile::init());
    #[allow(unused_mut)]
    let mut ctx: tauri::Context<tauri::Wry> = tauri::generate_context!();
    #[cfg(target_os = "android")]
    ota::layer(&mut ctx);
    #[cfg(desktop)]
    live::layer(&mut ctx);
    b
        .setup(|app| {
            crash_hook(data_dir(app.handle()).join("last-crash.txt"));   // 12.12: причина вылета — в журнал при следующем запуске
            secrets::init(data_dir(app.handle()));   // до всего, что читает токен и ключи друзей
            #[cfg(desktop)]
            live::start(app.handle());
            #[cfg(target_os = "android")]
            ota::start(app.handle());   // до открытия окна: какой интерфейс показывать
            if !RELEASE { if let Some(m) = lab_media(app.handle()) { lab::setup(m); } }
            else { let h = app.handle().clone(); tauri::async_runtime::spawn(async move { let _ = open_ui(h).await; }); }
            engine::start(Some(app.handle().clone()));
            if let Err(e) = offline::init(data_dir(app.handle()).join("offline")) { eprintln!("[offline] {e}"); }
            engine::set_resolver(Box::new(|id, tok, q| if offline::has(id) { Ok(format!("pulseya://s/{}{}", offline::PRE, id.split(':').next().unwrap_or(id))) } else { yaresolve::resolve(id, tok, q) }));   // 21.12 очередь движка в фоне
            engine::set_station(Box::new(|st, after, tok| yaresolve::station(st, after, tok).map(|l| l.into_iter().map(|t| {
                let meta = serde_json::json!({ "id": t["id"], "title": t["title"], "artist": t["artist"], "album": t["album"]["title"].as_str().unwrap_or(""), "cover": t["cover"].as_str().unwrap_or(""), "track": t });
                engine::NbItem { url: String::new(), id: meta["id"].as_str().unwrap_or("").to_string(), meta, ..Default::default() }
            }).collect())));
            // этап 5: перенос данных из Electron-версии — сам при первом запуске (решение владельца)
            let h = app.handle().clone();
            std::thread::Builder::new().name("pulse-migrate".into()).spawn(move || { migrate::auto(&h); lib_start(&h); if RELEASE { migrate::remove_electron(&h); } }).ok();
            // этап 6.3: временные файлы прошлой записи CD, Discord, «Сейчас онлайн», батарея
            cd::cleanup_all();
            #[cfg(desktop)]
            appicon::start(app.handle().clone(), data_dir(app.handle()));
            #[cfg(desktop)]
            extras::discord_start(app.handle().clone(), SOCIAL_URL);
            extras::online_start(data_dir(app.handle()), migrate::electron_dir());
            #[cfg(desktop)]
            extras::power_watch(app.handle().clone());
            updater::set_cache(app.path().app_cache_dir().ok());
            // 25.12 тестовая сборка Windows сама смотрит тестовую ленту (а не выпуски): обновление видно в «Обновлениях»
            #[cfg(windows)]
            if !RELEASE { let _ = updater::set_test_feed(Some(updater::TEST_FEED_WIN.into())); }
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("pulsetest", |ctx, req, responder| {
            let app = ctx.app_handle().clone();
            let path = req.uri().path().to_string();
            let range = range_of(&req);
            tauri::async_runtime::spawn_blocking(move || responder.respond(serve_test(&app, &path, range)));
        })
        .register_asynchronous_uri_scheme_protocol("pulsefile", |_ctx, req, responder| {
            let (sec, rest) = resp::split_uri(req.uri());
            let id = rest.split('/').next().unwrap_or("").to_string();
            let range = range_of(&req);
            tauri::async_runtime::spawn_blocking(move || responder.respond(localfile::serve(&sec, &id, range)));
        })
        .register_asynchronous_uri_scheme_protocol("pulseya", |_ctx, req, responder| {
            let (sec, rest) = resp::split_uri(req.uri());
            let id = rest.split('/').next().unwrap_or("").to_string();
            let range = range_of(&req);
            tauri::async_runtime::spawn(async move {
                let r = if sec == "s" { yastream::serve(&id, range).await } else { resp::plain(StatusCode::NOT_FOUND, "нет такого раздела") };
                responder.respond(r);
            });
        })
        .invoke_handler(tauri::generate_handler![off_list, off_del, off_stop, off_save, off_touch, off_pin, off_cfg, fit_set, live_go, live_ok, live_seen, appicon_get, appicon_set, mini_open, save_image, pick_files, save_report, env_info, open_ui, ya_fmt, lab_streams, lab_ya_log, lab_ya_log_last, lab_ya_recent, lab_nav_log, local_list, local_pick, local_pick_files, local_add, local_remove, local_rescan, local_hide, local_unhide, local_reveal, local_cover_set, local_cover_reset, local_pic_read, dsd_info, pack_info, dsd_convert, migrate_status, migrate_applied, migrate_restored, migrate_rerun, migrate_restore, social_get, social_set, social_old, ya_add, token_set, ya_login, engine_create, engine_keep, ota_ok, engine_drop, engine_open, engine_play, engine_pause, engine_seek, engine_volume, engine_rate, engine_state, engine_neighbors, engine_diag, device_name, engine_eq, engine_levels, engine_tap, engine_info, engine_stats, engine_devices, engine_devices_info, engine_set_device, upd_check, upd_prepare, upd_install, upd_restart, upd_ready, upd_test_feed, cd_piece, cd_drives, cd_begin, cd_put, cd_burn, cd_eject, cd_cancel, cdw_pick_files, cdw_pick_folder, cdw_add_paths, cdw_pick_out, cdw_open, cdw_write, cdw_finish, cdw_abort, cdw_reveal, discord_enable, discord_set, discord_state, online_get, dev_unlock, dev_devtools, perf_info, perf_slow, perf_unsafe, perf_relaunch, audio_cors, app_version, ya_http, last_crash])
        .build(ctx)
        .expect("не удалось запустить Пульс (Tauri)")
        .run(|app, ev| match ev {
            tauri::RunEvent::Exit => { cd::on_exit(); updater::on_exit(); }
            // окна закрылись сами (не «Выход» из меню): если это пересоздание окна после входа — не выходим
            tauri::RunEvent::ExitRequested { code: None, api, .. } if RELOGIN.load(Ordering::SeqCst) => api.prevent_exit(),
            // нажали на значок в Dock, а окна нет — открыть Пульс (в тестовой сборке окно открывается из лаборатории)
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { has_visible_windows: false, .. } if RELEASE => { let h = app.clone(); tauri::async_runtime::spawn(async move { let _ = open_ui(h).await; }); }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    #[test]
    /// свёрнутое окно масштаб не меняет
    #[cfg(desktop)] #[test] fn fit() { assert_eq!(super::fit_zoom(1280.0, 800.0, true), Some(1.0)); assert_eq!(super::fit_zoom(0.0, 0.0, true), None); assert_eq!(super::fit_zoom(160.0, 28.0, true), None); assert_eq!(super::fit_zoom(640.0, 600.0, true), Some(0.5)); assert_eq!(super::fit_zoom(640.0, 600.0, false), Some(1.0)); }
    fn picker_formats_are_indexed() {
        // всё, что можно выбрать в «Добавить файлы», медиатека правда разбирает
        for e in super::AUDIO_EXT { assert!(crate::library::audio_codec(e).is_some(), "{e}: выбрать можно, а в медиатеку не попадёт"); }
    }
    #[test]
    fn token_from_redirect() {
        use super::token_from_url as t;
        assert_eq!(t("https://music.yandex.ru/#access_token=y0_AgAAAAB-xyz_123&token_type=bearer&expires_in=31536000"), Some("y0_AgAAAAB-xyz_123".into()));
        assert_eq!(t("https://music.yandex.ru/#access_token=short"), None);
        assert_eq!(t("https://oauth.yandex.ru/authorize?response_type=token"), None);
        assert_eq!(t("https://x/#access_token=bad<script>alert(1)"), None);
    }
}
