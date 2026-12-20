//! 20.12 Android: прямая связь службы воспроизведения (Kotlin, ru.pulse.mobile.PulseNative) с движком — без окна.
//! Окно (WebView) в свёрнутом приложении Android может выполняться с большой задержкой или стоять, а звук идёт
//! из движка. Поэтому кнопки «Дальше / Назад» из шторки, с экрана блокировки и наушников движок выполняет сам
//! (соседей по очереди ему заранее присылает окно), а о смене трека сообщает службе — шторка обновляется сразу.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JValue};
use jni::sys::{jboolean, jint, JNI_FALSE, JNI_TRUE};
use jni::{JNIEnv, JavaVM};

static VM: OnceLock<JavaVM> = OnceLock::new();
static CLS: OnceLock<GlobalRef> = OnceLock::new();

/// PulseNative.init(): запомнить виртуальную машину и класс (вызывается из потока Java — там класс находится)
#[no_mangle]
pub extern "system" fn Java_ru_pulse_mobile_PulseNative_init(env: JNIEnv, class: JClass) {
    if let Ok(vm) = env.get_java_vm() { let _ = VM.set(vm); }
    if let Ok(g) = env.new_global_ref(&class) { let _ = CLS.set(g); }
    crate::engine::set_notify(Box::new(notify));
}

/// PulseNative.skip(dir): 1 — следующий, −1 — предыдущий. false — соседа нет (или движок не запущен): решает окно
#[no_mangle]
pub extern "system" fn Java_ru_pulse_mobile_PulseNative_skip(_env: JNIEnv, _class: JClass, dir: jint) -> jboolean {
    match crate::engine::get() { Some(e) if e.skip_main(dir) => JNI_TRUE, _ => JNI_FALSE }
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
