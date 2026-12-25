cpal 0.15.3 (github.com/RustAudio/cpal, Apache-2.0) с одной правкой Пульса: src/host/oboe/output_callback.rs — на Android
время звучания считалось в других часах, чем время вызова, и задержку вывода из них получить было нельзя. Нужна индикаторам уровня.
Когда перейдём на cpal 0.17+, где это исправлено, папку и [patch.crates-io] в Cargo.toml убрать.
