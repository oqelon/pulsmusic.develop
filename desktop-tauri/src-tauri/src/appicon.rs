//! 23.12 значок программы на выбор (Настройки → Оформление). Обычный — «klassika», он встроен в программу.
//! Windows: окно и панель задач — сразу; ярлыки (рабочий стол, «Пуск», закреплённые) — тоже сразу.
//! Mac: значок в Dock — сразу; у самой программы в Finder — NSWorkspace setIcon:forFile:.
//! После обновления установщик возвращает обычный значок, поэтому при запуске выбор применяется заново.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const IDS: [&str; 11] = ["klassika", "skladka", "bumaga", "piksel", "perlamutr", "st-vinil", "st-hrom", "st-strelka", "st-kasseta", "st-disk", "st-klavisha"];

#[cfg(windows)]
macro_rules! art { ($n:literal) => { include_bytes!(concat!("../appicons/", $n, ".ico")) as &'static [u8] }; }
#[cfg(not(windows))]
macro_rules! art { ($n:literal) => { include_bytes!(concat!("../appicons/", $n, ".png")) as &'static [u8] }; }
fn bytes(id: &str) -> Option<&'static [u8]> {
    Some(match id {
        "skladka" => art!("skladka"), "bumaga" => art!("bumaga"), "piksel" => art!("piksel"), "perlamutr" => art!("perlamutr"),
        "st-vinil" => art!("st-vinil"), "st-hrom" => art!("st-hrom"), "st-strelka" => art!("st-strelka"),
        "st-kasseta" => art!("st-kasseta"), "st-disk" => art!("st-disk"), "st-klavisha" => art!("st-klavisha"),
        _ => return None,
    })
}
fn state(dir: &Path) -> Value { std::fs::read_to_string(dir.join("appicon.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null) }
pub fn get(dir: &Path) -> String { state(dir)["id"].as_str().filter(|x| IDS.contains(x)).unwrap_or("klassika").to_string() }
fn save(dir: &Path, id: &str, ver: &str) -> Result<(), String> {
    let _ = std::fs::create_dir_all(dir);
    std::fs::write(dir.join("appicon.json"), json!({ "id": id, "ver": ver }).to_string()).map_err(|e| e.to_string())
}
/// файл выбранного значка на диске; у обычного файла нет
fn file(dir: &Path, id: &str) -> Result<Option<PathBuf>, String> {
    let Some(b) = bytes(id) else { return Ok(None) };
    let d = dir.join("appicon"); std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let f = d.join(format!("{id}.{}", if cfg!(windows) { "ico" } else { "png" }));
    if std::fs::metadata(&f).map(|m| m.len() != b.len() as u64).unwrap_or(true) { std::fs::write(&f, b).map_err(|e| e.to_string())?; }
    Ok(Some(f))
}
fn ver(app: &tauri::AppHandle) -> String { format!("{}#{}", app.package_info().version, crate::updater::build_no()) }

/// выбрать значок: { ok, files } — files: сменился ли значок и у ярлыков (Windows) или у программы в Finder (Mac)
pub fn set(app: &tauri::AppHandle, dir: &Path, id: &str) -> Result<Value, String> {
    if !IDS.contains(&id) { return Err("нет такого значка".into()); }
    let f = file(dir, id)?;
    live(app, f.as_deref());
    let files = keep(app, f.as_deref());
    save(dir, id, &if files { ver(app) } else { String::new() })?;
    Ok(json!({ "ok": true, "id": id, "files": files }))
}
/// при запуске: выбранный значок — на Dock сразу, у ярлыков — один раз после обновления
pub fn start(app: tauri::AppHandle, dir: PathBuf) {
    let id = get(&dir); if id == "klassika" { return; }
    let _ = std::thread::Builder::new().name("pulse-icon".into()).spawn(move || {
        let Ok(f) = file(&dir, &id) else { return };
        live(&app, f.as_deref());
        if state(&dir)["ver"].as_str() == Some(ver(&app).as_str()) { return; }
        std::thread::sleep(std::time::Duration::from_secs(12));   // не мешаем запуску
        if get(&dir) == id && keep(&app, f.as_deref()) { let _ = save(&dir, &id, &ver(&app)); }
    });
}
/// новое окно (главное, мини-плеер, вход) — сразу с выбранным значком
pub fn window(w: &tauri::WebviewWindow, dir: &Path) {
    #[cfg(windows)]
    { let id = get(dir); if id != "klassika" { if let (Ok(Some(f)), Ok(h)) = (file(dir, &id), w.hwnd()) { win::set(h.0 as _, Some(&f)); } } }
    #[cfg(not(windows))]
    { let _ = (w, dir); }
}

#[cfg(windows)]
fn live(app: &tauri::AppHandle, f: Option<&Path>) {
    use tauri::Manager;
    for w in app.webview_windows().values() { if let Ok(h) = w.hwnd() { win::set(h.0 as _, f); } }
}
#[cfg(windows)]
fn keep(_app: &tauri::AppHandle, f: Option<&Path>) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let r = win::links(&exe, f, None);
    win::refresh();
    r.is_some()
}
#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHGetFolderPathW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, LoadImageW, SendMessageW, IMAGE_ICON, LR_LOADFROMFILE, SM_CXICON, SM_CXSMICON, WM_SETICON};
    /// большой значок (панель задач, Alt+Tab) и маленький (заголовок)
    pub fn set(hwnd: isize, f: Option<&Path>) {
        let name: Vec<u16> = f.map(|p| p.as_os_str().encode_wide().chain(Some(0)).collect()).unwrap_or_default();
        unsafe {
            for (kind, m) in [(1usize, SM_CXICON), (0usize, SM_CXSMICON)] {
                let n = GetSystemMetrics(m);
                // обычный значок — из самой программы (tauri-build кладёт его под номером 32512)
                let h = if name.is_empty() { LoadImageW(GetModuleHandleW(std::ptr::null()), 32512 as *const u16, IMAGE_ICON, n, n, 0) }
                    else { LoadImageW(std::ptr::null_mut(), name.as_ptr(), IMAGE_ICON, n, n, LR_LOADFROMFILE) };
                if !h.is_null() { SendMessageW(hwnd as _, WM_SETICON, kind, h as isize); }
            }
        }
    }
    // Ярлык Windows (IShellLinkW + IPersistFile) напрямую: русские имена и папки работают при любом языке системы,
    // а сценарий PowerShell с WScript.Shell на нерусской Windows такие ярлыки не видит
    type P = *mut c_void;
    const fn guid(a: u32) -> GUID { GUID { data1: a, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] } }
    pub struct Link { l: P, f: P }
    macro_rules! vt { ($o:expr, $n:expr, fn($($t:ty),*) -> $r:ty) => { std::mem::transmute::<P, unsafe extern "system" fn(P $(, $t)*) -> $r>(*(*($o as *mut *mut P)).add($n)) }; }
    fn wide(p: &Path) -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() }
    fn from(b: &[u16]) -> std::path::PathBuf { let n = b.iter().position(|&c| c == 0).unwrap_or(b.len()); std::ffi::OsString::from_wide(&b[..n]).into() }
    impl Link {
        pub fn new() -> Option<Link> {
            unsafe {
                let mut l: P = std::ptr::null_mut();
                if CoCreateInstance(&guid(0x0002_1401), std::ptr::null_mut(), 1, &guid(0x0002_14F9), &mut l) < 0 || l.is_null() { return None; }
                let mut f: P = std::ptr::null_mut();
                if vt!(l, 0, fn(*const GUID, *mut P) -> i32)(l, &guid(0x0000_010B), &mut f) < 0 || f.is_null() { vt!(l, 2, fn() -> u32)(l); return None; }
                Some(Link { l, f })
            }
        }
        pub fn load(&self, p: &Path) -> bool { unsafe { vt!(self.f, 5, fn(*const u16, u32) -> i32)(self.f, wide(p).as_ptr(), 2) >= 0 } }
        pub fn save(&self, p: &Path) -> bool { unsafe { vt!(self.f, 6, fn(*const u16, i32) -> i32)(self.f, wide(p).as_ptr(), 1) >= 0 } }
        pub fn target(&self) -> std::path::PathBuf { let mut b = [0u16; 1024]; unsafe { vt!(self.l, 3, fn(*mut u16, i32, P, u32) -> i32)(self.l, b.as_mut_ptr(), 1024, std::ptr::null_mut(), 0); } from(&b) }
        pub fn set_icon(&self, p: &Path) -> bool { unsafe { vt!(self.l, 17, fn(*const u16, i32) -> i32)(self.l, wide(p).as_ptr(), 0) >= 0 } }
        #[cfg(test)]
        pub fn icon(&self) -> std::path::PathBuf { let mut b = [0u16; 1024]; let mut n = 0i32; unsafe { vt!(self.l, 16, fn(*mut u16, i32, *mut i32) -> i32)(self.l, b.as_mut_ptr(), 1024, &mut n); } from(&b) }
        #[cfg(test)]
        pub fn set_target(&self, p: &Path) -> bool { unsafe { vt!(self.l, 20, fn(*const u16) -> i32)(self.l, wide(p).as_ptr()) >= 0 } }
    }
    impl Drop for Link { fn drop(&mut self) { unsafe { vt!(self.f, 2, fn() -> u32)(self.f); vt!(self.l, 2, fn() -> u32)(self.l); } } }
    pub fn com<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
        std::thread::spawn(move || unsafe { let c = CoInitializeEx(std::ptr::null(), 2) >= 0; let r = f(); if c { CoUninitialize(); } r }).join().ok()
    }
    fn folder(id: i32) -> Option<std::path::PathBuf> { let mut b = [0u16; 1024]; (unsafe { SHGetFolderPathW(std::ptr::null_mut(), id, std::ptr::null_mut(), 0, b.as_mut_ptr()) } >= 0).then(|| from(&b)) }
    fn walk(d: &Path, deep: u32, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { if deep > 0 { walk(&p, deep - 1, out); } }
            else if p.extension().map_or(false, |x| x.eq_ignore_ascii_case("lnk")) { out.push(p); }
        }
    }
    /// ярлыки на эту программу; Some(сколько сменилось), None — какой-то ярлык записать не удалось
    pub fn links(exe: &Path, f: Option<&Path>, dirs: Option<Vec<std::path::PathBuf>>) -> Option<u32> {
        let ico = std::path::PathBuf::from(f.unwrap_or(exe).to_string_lossy().trim_start_matches(r"\\?\").to_string());
        let me = exe.canonicalize().ok()?;
        com(move || {
            // рабочий стол и «Пуск» (свои и общие), «Быстрый запуск» — в нём же закреплённые на панели задач
            let dirs = dirs.unwrap_or_else(|| { let mut d: Vec<_> = [0x10, 0x19, 0x02, 0x17].iter().filter_map(|&i| folder(i)).collect(); if let Some(a) = folder(0x1a) { d.push(a.join(r"Microsoft\Internet Explorer\Quick Launch")); } d });
            let mut all = Vec::new(); for d in &dirs { walk(d, 4, &mut all); }
            let (mut n, mut bad) = (0, 0);
            for p in all {
                let Some(k) = Link::new() else { return None };
                if !k.load(&p) || k.target().canonicalize().map_or(true, |t| t != me) { continue; }
                if k.set_icon(&ico) && k.save(&p) { n += 1; unsafe { SHChangeNotify(0x2000, 5, wide(&p).as_ptr() as _, std::ptr::null()); } }
                else { bad += 1; eprintln!("[appicon] ярлык не записан: {}", p.display()); }
            }
            // общий ярлык без прав администратора не записать — это не сбой, если свой сменился
            if bad > 0 && n == 0 { None } else { Some(n) }
        }).flatten()
    }
    /// Проводник перечитывает значки
    pub fn refresh() {
        use std::os::windows::process::CommandExt;
        unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()); }
        let _ = std::process::Command::new("ie4uinit.exe").arg("-show").creation_flags(0x0800_0000).spawn();
    }
}

#[cfg(target_os = "macos")]
fn live(app: &tauri::AppHandle, f: Option<&Path>) {
    let f = f.map(|p| p.to_path_buf());
    let _ = app.run_on_main_thread(move || mac::dock(f.as_deref()));
}
#[cfg(target_os = "macos")]
fn keep(app: &tauri::AppHandle, f: Option<&Path>) -> bool {
    let Some(b) = std::env::current_exe().ok().and_then(|e| e.ancestors().find(|p| p.extension().map_or(false, |x| x == "app")).map(|p| p.to_path_buf())) else { return false };
    if b.to_string_lossy().contains("/AppTranslocation/") { return false; }   // запущена не из «Программ» — папка только для чтения
    let (tx, rx) = std::sync::mpsc::channel();
    let f = f.map(|p| p.to_path_buf());
    if app.run_on_main_thread(move || { let _ = tx.send(mac::bundle(&b, f.as_deref())); }).is_err() { return false; }
    rx.recv_timeout(std::time::Duration::from_secs(8)).unwrap_or(false)
}
#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_char, c_void, CString};
    use std::path::Path;
    type Id = *mut c_void;
    #[link(name = "objc")]
    extern "C" { fn objc_getClass(n: *const c_char) -> Id; fn sel_registerName(n: *const c_char) -> Id; fn objc_msgSend(); }
    #[link(name = "AppKit", kind = "framework")]
    extern "C" {}
    fn cls(n: &str) -> Id { let c = CString::new(n).unwrap(); unsafe { objc_getClass(c.as_ptr()) } }
    fn sel(n: &str) -> Id { let c = CString::new(n).unwrap(); unsafe { sel_registerName(c.as_ptr()) } }
    unsafe fn m0(o: Id, s: &str) -> Id { let f: unsafe extern "C" fn(Id, Id) -> Id = std::mem::transmute(objc_msgSend as *const ()); f(o, sel(s)) }
    unsafe fn m1(o: Id, s: &str, a: Id) -> Id { let f: unsafe extern "C" fn(Id, Id, Id) -> Id = std::mem::transmute(objc_msgSend as *const ()); f(o, sel(s), a) }
    unsafe fn text(s: &str) -> Id { let c = CString::new(s).unwrap_or_default(); m1(cls("NSString"), "stringWithUTF8String:", c.as_ptr() as Id) }
    unsafe fn image(f: Option<&Path>) -> Id { match f { Some(p) => m1(m0(cls("NSImage"), "alloc"), "initWithContentsOfFile:", text(&p.to_string_lossy())), None => std::ptr::null_mut() } }
    /// значок в Dock у запущенной программы; None — обычный
    pub fn dock(f: Option<&Path>) {
        unsafe { let i = image(f); if f.is_some() && i.is_null() { return; } m1(m0(cls("NSApplication"), "sharedApplication"), "setApplicationIconImage:", i); if !i.is_null() { m0(i, "release"); } }
    }
    /// значок самой программы (Finder, Launchpad, Dock после выхода)
    pub fn bundle(b: &Path, f: Option<&Path>) -> bool {
        unsafe {
            let i = image(f); if f.is_some() && i.is_null() { return false; }
            let g: unsafe extern "C" fn(Id, Id, Id, Id, usize) -> u8 = std::mem::transmute(objc_msgSend as *const ());
            let ok = g(m0(cls("NSWorkspace"), "sharedWorkspace"), sel("setIcon:forFile:options:"), i, text(&b.to_string_lossy()), 0) != 0;
            if !i.is_null() { m0(i, "release"); }
            ok
        }
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
fn live(_: &tauri::AppHandle, _: Option<&Path>) {}
#[cfg(not(any(windows, target_os = "macos")))]
fn keep(_: &tauri::AppHandle, _: Option<&Path>) -> bool { false }

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("pulse-appicon-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
    #[test]
    fn choice_is_kept_and_files_exist() {
        let d = tmp("st");
        assert_eq!(get(&d), "klassika");
        for id in IDS { save(&d, id, "1").unwrap(); assert_eq!(get(&d), id); let f = file(&d, id).unwrap(); assert_eq!(f.is_none(), id == "klassika"); if let Some(f) = f { assert!(std::fs::metadata(f).unwrap().len() > 5000); } }
        std::fs::write(d.join("appicon.json"), "{\"id\":\"../x\"}").unwrap();
        assert_eq!(get(&d), "klassika");
    }
    /// ярлык с русским именем получает выбранный значок, чужой ярлык не трогаем, обычный значок возвращается
    #[cfg(windows)]
    #[test]
    fn shortcuts_change() {
        let d = tmp("Ярлыки"); let sub = d.join("Пуск"); std::fs::create_dir_all(&sub).unwrap(); let exe = std::env::current_exe().unwrap();
        let other = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("notepad.exe");
        let (mine, alien) = (sub.join("Пульс 音.lnk"), d.join("Блокнот.lnk"));
        { let (a, b, e) = (mine.clone(), alien.clone(), exe.clone()); assert!(win::com(move || { let k = win::Link::new().unwrap(); let x = k.set_target(&e) && k.save(&a); let k = win::Link::new().unwrap(); x && k.set_target(&other) && k.save(&b) }).unwrap()); }
        let icon = |p: &Path| { let p = p.to_path_buf(); win::com(move || { let k = win::Link::new().unwrap(); assert!(k.load(&p)); k.icon() }).unwrap() };
        let f = file(&d, "st-vinil").unwrap().unwrap();
        assert_eq!(win::links(&exe, Some(&f), Some(vec![d.clone()])), Some(1));
        assert_eq!(icon(&mine).canonicalize().unwrap(), f.canonicalize().unwrap()); assert!(icon(&alien).as_os_str().is_empty());
        assert_eq!(win::links(&exe, None, Some(vec![d.clone()])), Some(1));
        assert_eq!(icon(&mine).canonicalize().unwrap(), exe.canonicalize().unwrap());
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn bundle_icon_changes() {
        let d = tmp("mac"); let b = d.join("Проба.app"); std::fs::create_dir_all(b.join("Contents")).unwrap();
        let f = file(&d, "st-vinil").unwrap().unwrap();
        assert!(mac::bundle(&b, Some(&f))); assert!(b.join("Icon\r").exists());
        assert!(mac::bundle(&b, None)); assert!(!b.join("Icon\r").exists());
    }
}
