//! 20.12 Android: прямая связь службы воспроизведения (Kotlin, ru.pulse.mobile.PulseNative) с движком — без окна.
//! Окно (WebView) в свёрнутом приложении Android может выполняться с большой задержкой или стоять, а звук идёт
//! из движка. Поэтому кнопки «Дальше / Назад» из шторки, с экрана блокировки и наушников движок выполняет сам
//! (соседей по очереди ему заранее присылает окно), а о смене трека сообщает службе — шторка обновляется сразу.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JValue};
use jni::sys::{jboolean, jdouble, jdoubleArray, jint, JNI_FALSE, JNI_TRUE};
use jni::{JNIEnv, JavaVM};

static VM: OnceLock<JavaVM> = OnceLock::new();
static CLS: OnceLock<GlobalRef> = OnceLock::new();

/// PulseNative.init(): запомнить виртуальную машину и класс (вызывается из потока Java — там класс находится)
#[no_mangle]
pub extern "system" fn Java_ru_pulse_mobile_PulseNative_init(env: JNIEnv, class: JClass) {
    if let Ok(vm) = env.get_java_vm() { let _ = VM.set(vm); }
    if let Ok(g) = env.new_global_ref(&class) { let _ = CLS.set(g); }
    crate::engine::set_notify(Box::new(notify));
    crate::engine::set_on_state(Box::new(on_state));
}

/// PulseNative.skip(dir): 1 — следующий, −1 — предыдущий. false — соседа нет (или движок не запущен): решает окно
#[no_mangle]
pub extern "system" fn Java_ru_pulse_mobile_PulseNative_skip(_env: JNIEnv, _class: JClass, dir: jint) -> jboolean {
    match crate::engine::get() { Some(e) if e.skip_main(dir) => JNI_TRUE, _ => JNI_FALSE }
}

/// PulseNative.play(on): играть / пауза без окна. false — движку нечего играть: решает окно
#[no_mangle]
pub extern "system" fn Java_ru_pulse_mobile_PulseNative_play(_env: JNIEnv, _class: JClass, on: jboolean) -> jboolean {
    match crate::engine::get() { Some(e) if e.main_play(on != JNI_FALSE) => JNI_TRUE, _ => JNI_FALSE }
}

/// PulseNative.seek(секунды)
#[no_mangle]
pub extern "system" fn Java_ru_pulse_mobile_PulseNative_seek(_env: JNIEnv, _class: JClass, t: jdouble) -> jboolean {
    match crate::engine::get() { Some(e) if e.main_seek(t) => JNI_TRUE, _ => JNI_FALSE }
}

/// PulseNative.state(): [играет, звук идёт, загружен, место, длительность, скорость] или null — основного голоса нет
#[no_mangle]
pub extern "system" fn Java_ru_pulse_mobile_PulseNative_state(env: JNIEnv, _class: JClass) -> jdoubleArray {
    let Some(s) = crate::engine::get().and_then(|e| e.main_state()) else { return std::ptr::null_mut() };
    let b = |x: bool| if x { 1.0 } else { 0.0 };
    let v = [b(s.playing), b(s.moving), b(s.loaded), s.t, if s.d.is_finite() { s.d } else { 0.0 }, s.rate];
    let Ok(a) = env.new_double_array(v.len() as i32) else { return std::ptr::null_mut() };
    if env.set_double_array_region(&a, 0, &v).is_err() { return std::ptr::null_mut(); }
    a.into_raw()
}

/// PulseNative.art(номер): путь к файлу обложки своей музыки или null
#[no_mangle]
pub extern "system" fn Java_ru_pulse_mobile_PulseNative_art<'a>(mut env: JNIEnv<'a>, _class: JClass<'a>, id: jni::objects::JString<'a>) -> jni::sys::jstring {
    let Ok(id) = env.get_string(&id).map(|s| String::from(s)) else { return std::ptr::null_mut() };
    match crate::localfile::cover_path(&id).and_then(|p| env.new_string(p.to_string_lossy()).ok()) { Some(s) => s.into_raw(), None => std::ptr::null_mut() }
}

/// состояние основного голоса изменилось — PulseNative.onState()
fn on_state() {
    let (Some(vm), Some(cls)) = (VM.get(), CLS.get()) else { return };
    let Ok(mut env) = vm.attach_current_thread_permanently() else { return };
    let class: &JClass = cls.as_obj().into();
    let _ = env.call_static_method(class, "onState", "()V", &[]);
    if env.exception_check().unwrap_or(false) { let _ = env.exception_clear(); }
}

/// движок сменил трек сам — сообщить службе: PulseNative.onAdvance(json)
fn notify(msg: String) {
    let (Some(vm), Some(cls)) = (VM.get(), CLS.get()) else { return };
    let Ok(mut env) = vm.attach_current_thread_permanently() else { return };
    let Ok(js) = env.new_string(&msg) else { return };
    let class: &JClass = cls.as_obj().into();
    let _ = env.call_static_method(class, "onAdvance", "(Ljava/lang/String;)V", &[JValue::Object(&js)]);
    if env.exception_check().unwrap_or(false) { let _ = env.exception_clear(); }
    let _ = env.delete_local_ref(js);
}
