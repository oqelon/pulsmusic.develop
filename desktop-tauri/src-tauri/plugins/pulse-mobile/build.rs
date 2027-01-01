// Команды, которые выполняет Kotlin-часть (android/): права на них выдаются в capabilities программы.
const COMMANDS: &[&str] = &["media", "stop", "bars", "install", "state", "crash", "pushcfg", "notifyshow", "appicon", "pic", "music", "outs", "btset", "quiet"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).android_path("android").build();
}
