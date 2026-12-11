//! Android-часть «Пульса» (Kotlin — в android/): служба фонового воспроизведения с плеером в шторке и на экране
//! блокировки, системные отступы экрана (строка состояния, жесты, вырез, клавиатура), цвет значков строки
//! состояния, установка скачанного обновления. Команды для окна выполняет Kotlin напрямую
//! (`plugin:pulse-mobile|media` и т. д.); из Rust нужна только установка обновления.
use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime,
};

pub struct PulseMobile<R: Runtime> {
    #[cfg(target_os = "android")]
    handle: tauri::plugin::PluginHandle<R>,
    #[cfg(not(target_os = "android"))]
    _r: std::marker::PhantomData<fn() -> R>,
}

impl<R: Runtime> PulseMobile<R> {
    /// открыть установщик Android для скачанного APK (человек подтверждает установку сам — так требует Android)
    pub fn install(&self, path: &str) -> Result<serde_json::Value, String> {
        #[cfg(target_os = "android")]
        {
            return self.handle.run_mobile_plugin::<serde_json::Value>("install", serde_json::json!({ "path": path })).map_err(|e| e.to_string());
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = path;
            Err("установка APK — только на Android".into())
        }
    }
}

pub trait PulseMobileExt<R: Runtime> {
    fn pulse_mobile(&self) -> &PulseMobile<R>;
}
impl<R: Runtime, T: Manager<R>> PulseMobileExt<R> for T {
    fn pulse_mobile(&self) -> &PulseMobile<R> { self.state::<PulseMobile<R>>().inner() }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("pulse-mobile")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let m = PulseMobile { handle: api.register_android_plugin("ru.pulse.mobile", "PulsePlugin")? };
            #[cfg(not(target_os = "android"))]
            let m = { let _ = api; PulseMobile::<R> { _r: std::marker::PhantomData } };
            app.manage(m);
            Ok(())
        })
        .build()
}
