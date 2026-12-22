# Обновления Android «по воздуху»

Интерфейс (index.html, app.js, app.css, картинки, звуки) обновляется без APK. Kotlin, Rust, плагины, библиотеки, разрешения — только APK.

| Часть | Где |
|---|---|
| Программа: лента, подпись, докачка, переключение, откат | `src-tauri/src/ota.rs` |
| Выбор «по воздуху» или APK | `src-tauri/src/updater.rs`, `check()` |
| Музыка при перезапуске интерфейса | `engine_keep` (engine.rs), `saveHand` / `_take` (engineAudio.js), `hand()` (player.js) |
| Сборка, подпись, публикация | `tools/ota.py` |
| Проверка на эмуляторе | `tools/android-ota.py`, проверки Rust — в конце `ota.rs` |

## Сервер
Обычные файлы, программ на сервере не нужно: `updates/ota/` ветки `main` (raw.githubusercontent.com и копия jsDelivr).
- `android.json` — `{ "payload": "<json строкой>", "sig": "<Ed25519, base64>" }`; подписано `"PULSE-OTA-V1\n" + payload`.
- payload: `seq` (растёт с каждой публикацией), `channel: "android"`, `minSupported` (старее — обновление обязательное), `packages[]`:
  `version, minShell, maxShell, minAndroid, urls[], size, sha256, notes[], mandatory, date`.
- `<версия>/ui.pak` — пакет; `shells.json` — отпечатки выпущенных APK (для tools/ota.py).

Чтобы раздавать со своего сервера: выложить те же файлы, добавить адрес в `FEEDS` (ota.rs) и `RAW` (ota.py). Нужны HTTPS и, для докачки, Range.
Закрытый ключ — только у разработчика. Утёкший сервер без ключа ничего подменить не может.

## Публикация
1. `python3 tools/ota.py need <main>` — нужен ли APK.
2. Нужен: обычный выпуск, после подписи APK `ota.py shell <версия> <ключ> <main>`.
3. Не нужен: обычный выпуск для компьютера без APK, затем `ota.py publish <версия> <ключ> <main>` (раньше `sign-release.py`).
4. `ota.py check <main>`, коммит и push `main`.

## Откат
Новая версия — на испытании, пока интерфейс не вызовет `ota_ok`. Не ответил 45 с или два запуска подряд — возвращается прежняя; после двух неудач пакет больше не предлагается.
