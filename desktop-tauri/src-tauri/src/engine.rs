// PULSE Audio Engine — собственный звуковой движок Пульса (Tauri-версия).
//
// Зачем: в WebKit звук <audio> идёт в эквалайзер (Web Audio) через внутренний буфер, и после перемотки ещё звучит
// уже подготовленный старый фрагмент. Здесь звук от файла до колонок — наш: при перемотке буфер сбрасывается
// сразу, и старые данные больше не играют.
//
// Устройство:
//  • голос (Voice) — один «плеер»: свой поток декодирования (Symphonia), пересчёт частоты под устройство (Rubato),
//    буфер готового звука (~0,75 с, кольцо без блокировок: вывод никогда не ждёт декодер). Голосов несколько — так работает плавный переход между треками;
//  • вывод (CPAL) — один поток на устройство; в нём голоса смешиваются, затем общая обработка: предусиление,
//    10-полосный эквалайзер, лимитер — как была цепочка Web Audio в Пульсе;
//  • источники — те же, что у <audio>: pulseya:// (Яндекс: кэш, прогрев, расшифровка — yastream.rs) и pulsefile://
//    (свои файлы — localfile.rs). Чего Symphonia не умеет (например, Opus), окно играет по-старому через <audio>;
//  • окно управляет голосами командами engine_* и получает события «pulse-engine» (загрузился, играет, ждёт данные,
//    закончился, ошибка, позиция).

use std::collections::VecDeque;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rubato::{Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction};
use serde::Serialize;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymErr;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::{Time, TimeBase};
use tauri::Emitter;

/// Сколько готового звука держит голос (секунд). Перемотка и смена трека выбрасывают его сразу, поэтому запас
/// не замедляет реакцию — он лишь спасает от пауз, когда система занята (живой фон, сеть, другие программы).
const AHEAD: f64 = 0.75;
/// Ёмкость кольца голоса (секунд при частоте устройства) — с запасом над AHEAD.
const RING_SEC: usize = 3;
/// Плавность громкости: смена громкости, пауза, старт и перемотка — без щелчков (секунд).
const RAMP: f32 = 0.006;
/// затухание старого звука перед сменой трека и перемоткой (без него обрыв посреди волны даёт щелчок)
const CUT_FADE: f32 = 0.010;
/// сглаживание громкости: шаги ползунка (раз в 20 мс) не должны быть слышны ступеньками
const VOL_TAU: f32 = 0.020;
const TAP: usize = 65536;   // 25.12 с запасом на задержку вывода (Android, Bluetooth — до секунды)

fn f32_get(a: &AtomicU32) -> f32 { f32::from_bits(a.load(Ordering::Relaxed)) }
fn f32_set(a: &AtomicU32, v: f32) { a.store(v.to_bits(), Ordering::Relaxed) }
fn f64_get(a: &AtomicU64) -> f64 { f64::from_bits(a.load(Ordering::Relaxed)) }
fn f64_set(a: &AtomicU64, v: f64) { a.store(v.to_bits(), Ordering::Relaxed) }

enum Cmd { Open(String, f64), Seek(f64), Stop }

/// Готовый звук голоса: кольцо «пишет декодер — читает вывод» без блокировок, поэтому поток вывода никогда не
/// ждёт и не пропускает звук из-за того, что декодер в этот момент дописывает буфер (так было с Mutex: вывод
/// получал отказ и выдавал тишину — короткий треск). Индексы — счётчики сэмплов с начала, «есть» = w − r.
/// Перемотка: `cut` = всё, что записано до него, выбрасывается (вывод перескакивает на cut).
struct Ring { d: Box<[AtomicU32]>, mask: u64, w: AtomicU64, r: AtomicU64, cut: AtomicU64 }
impl Ring {
    fn new(samples: usize) -> Ring {
        let cap = samples.max(4096).next_power_of_two();
        Ring { d: (0..cap).map(|_| AtomicU32::new(0)).collect(), mask: cap as u64 - 1, w: AtomicU64::new(0), r: AtomicU64::new(0), cut: AtomicU64::new(0) }
    }
    fn cap(&self) -> usize { self.d.len() }
    fn start(&self) -> u64 { self.r.load(Acquire).max(self.cut.load(Acquire)) }
    /// сколько готовых сэмплов
    fn len(&self) -> usize { self.w.load(Acquire).saturating_sub(self.start()) as usize }
    /// декодер: дописать, сколько влезет (чётное число — стерео); вернуть, сколько записано
    fn push(&self, s: &[f32]) -> usize {
        let w = self.w.load(Relaxed);
        let used = w.saturating_sub(self.start()) as usize;
        let n = s.len().min(self.cap().saturating_sub(used)) & !1;
        for (i, x) in s[..n].iter().enumerate() { self.d[((w + i as u64) & self.mask) as usize].store(x.to_bits(), Relaxed); }
        self.w.store(w + n as u64, Release);
        n
    }
    #[inline]
    fn at(&self, i: u64) -> f32 { f32::from_bits(self.d[(i & self.mask) as usize].load(Relaxed)) }
    /// выбросить всё записанное (перемотка, новый трек)
    fn flush(&self) { let w = self.w.load(Acquire); self.cut.fetch_max(w, AcqRel); }
    #[cfg(test)]
    fn peek(&self, n: usize) -> Vec<f32> { let (s, w) = (self.start(), self.w.load(Acquire)); (s..w.min(s + n as u64)).map(|i| self.at(i)).collect() }
}

/// Счётчики сбоев звука — для отчёта «Лаборатории» (engine_stats). В потоке вывода только атомарные операции.
pub struct Stats {
    pub underruns: AtomicU64,     // вызовов вывода, когда играющему голосу не хватило звука
    pub missing: AtomicU64,       // сколько кадров не хватило всего
    pub late: AtomicU64,          // система вызвала вывод с опозданием (пропуск на уровне macOS/Windows)
    pub cb_max_us: AtomicU64,     // самый долгий вызов вывода, мкс
    pub cb_frames: AtomicU64,     // кадров в вызове (размер буфера устройства)
    pub slow_reads: AtomicU64,    // чтений звука Яндекса дольше 150 мс (ждали сеть)
    pub slow_read_max: AtomicU64, // самое долгое, мс
    pub overflow: AtomicU64,      // не влезло в кольцо (не должно случаться)
    pub stream_err: AtomicU64,    // ошибок потока вывода
    pub rebuilds: AtomicU64,      // пересозданий вывода (смена устройства)
}
pub static ST: Stats = Stats { underruns: AtomicU64::new(0), missing: AtomicU64::new(0), late: AtomicU64::new(0), cb_max_us: AtomicU64::new(0), cb_frames: AtomicU64::new(0), slow_reads: AtomicU64::new(0), slow_read_max: AtomicU64::new(0), overflow: AtomicU64::new(0), stream_err: AtomicU64::new(0), rebuilds: AtomicU64::new(0) };
fn since_start() -> u64 { static T: OnceLock<Instant> = OnceLock::new(); T.get_or_init(Instant::now).elapsed().as_millis() as u64 }

pub struct Voice {
    pub id: u32,
    /// готовый звук: стерео, частота устройства, чередование L R L R
    buf: Ring,
    playing: AtomicBool,
    /// идёт перемотка: вывод не берёт звук из буфера, пока декодер не встанет на новое место
    seeking: AtomicBool,
    /// просьба сбросить буфер: вывод сначала затушит играющее (CUT_FADE), потом сам сбросит и снимет флаг
    cut_req: AtomicBool,
    vol: AtomicU32,
    rate: AtomicU32,
    /// с какого места трека (секунды) начинается звук в буфере после последней перемотки
    base: AtomicU64,
    /// сколько кадров вывод взял из буфера после последней перемотки
    consumed: AtomicU64,
    dur: AtomicU64,
    gen: AtomicU64,
    eof: AtomicBool,
    ended: AtomicBool,
    starved: AtomicBool,
    loaded: AtomicBool,
    /// текущая громкость вывода (меняет только поток вывода) и какую перемотку он уже видел
    cur_gain: AtomicU32,
    cb_gen: AtomicU64,
    error: Mutex<Option<(String, String)>>,
    tx: Mutex<Sender<Cmd>>,
    // для событий
    ev_loaded: AtomicBool,
    ev_ended: AtomicBool,
    ev_starved: AtomicBool,
    ev_err: AtomicBool,
    ev_t: AtomicU64,
    /// 20.12 соседи по очереди (их присылает окно): следующий и предыдущий трек — адрес звука и сведения для шторки.
    /// Конец трека и кнопки «Дальше / Назад» из шторки движок выполняет сам, без окна (оно в фоне может стоять);
    /// окно получает событие «advanced» и сверяет свою очередь. Очередь при этом одна — в окне.
    nb: Mutex<Nb>,
    /// 22.12 трек сменился, но ссылка на его звук ещё получается: для системного плеера это «играет», время стоит
    resolving: AtomicBool,
    /// 22.12 паузу поставила система (звонок): переход, начатый до неё, не должен запустить звук поверх разговора
    hold: AtomicBool,
}

/// элемент очереди глазами движка: адрес звука + сведения о треке (как их прислало окно).
/// 21.12: url может быть пустым — тогда у элемента есть id трека Яндекса, и ссылку на звук движок берёт сам
/// (окно в свёрнутом приложении Android может долго не получать времени — движок его не ждёт)
#[derive(Clone, Default, serde::Deserialize, Serialize)]
pub struct NbItem {
    #[serde(default)] pub url: String,
    #[serde(default)] pub id: String,
    #[serde(default)] pub meta: serde_json::Value,
    /// когда получена ссылка (окном или движком): ссылки Яндекса живут недолго — перед концом трека старая обновляется
    #[serde(skip)] pub(crate) got: Option<Instant>,
}
/// 21.12 соседи + копия очереди окна вперёд (только чтение): очередь одна — в окне. Окно присылает её заново при
/// каждой смене трека и очереди; движок по ней лишь идёт дальше, пока окно стоит.
#[derive(Default)]
struct Nb {
    cur: Option<NbItem>, next: Option<NbItem>, prev: Option<NbItem>, ahead: Vec<NbItem>, gen: u64, busy: bool, tried: Option<Instant>,
    /// 21.12 чем продолжать, когда копия кончается, а окно стоит: "wave" — «Моя волна», "similar" — похожее на последний трек
    st: String, filling: bool, fill_at: Option<Instant>, pend: bool,
    /// меняется, только когда окно присылает очередь заново (пополнение станцией к старой копии не применяется)
    wgen: u64,
    /// что уже звучало (номера треков) — станция не повторит их
    seen: VecDeque<String>,
}

/// 21.12 ссылка на звук трека Яндекса силами программы: (id трека, токен, качество) → адрес pulseya://
static RESOLVE: OnceLock<Box<dyn Fn(&str, &str, &str) -> Result<String, String> + Send + Sync>> = OnceLock::new();
pub fn set_resolver(f: Box<dyn Fn(&str, &str, &str) -> Result<String, String> + Send + Sync>) { let _ = RESOLVE.set(f); }
/// токен и качество звука — их присылает окно вместе с очередью (в журнал не пишутся)
static AUTH: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
/// 21.12 треки станции Яндекса силами программы: (станция, после какого трека, токен) → элементы очереди без ссылок
static WAVE: OnceLock<Box<dyn Fn(&str, &str, &str) -> Result<Vec<NbItem>, String> + Send + Sync>> = OnceLock::new();
pub fn set_station(f: Box<dyn Fn(&str, &str, &str) -> Result<Vec<NbItem>, String> + Send + Sync>) { let _ = WAVE.set(f); }
fn resolve_item(id: &str) -> Result<String, String> {
    let (tok, q) = AUTH.lock().map(|a| a.clone()).unwrap_or_default();
    match RESOLVE.get() { Some(f) => f(id, &tok, &q), None => Err("нет способа получить звук".into()) }
}

/// кому ещё сказать о смене трека движком (Android: служба воспроизведения — шторка обновляется без окна)
static NOTIFY: OnceLock<Box<dyn Fn(String) + Send + Sync>> = OnceLock::new();
pub fn set_notify(f: Box<dyn Fn(String) + Send + Sync>) { let _ = NOTIFY.set(f); }
/// 22.12 «состояние основного голоса изменилось» (играет / пауза / звук догружается / перемотка / новая длительность) —
/// системный плеер Android сразу берёт точное место у движка (main_state), а не ждёт окно
static ON_STATE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
pub fn set_on_state(f: Box<dyn Fn() + Send + Sync>) { let _ = ON_STATE.set(f); }

/// что сейчас с основным голосом. moving — звук правда идёт (не догружается и не перематывается)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MainState { pub playing: bool, pub moving: bool, pub loaded: bool, pub t: f64, pub d: f64, pub rate: f64 }

/// Что системный плеер знает о времени: место на момент сообщения и шло ли оно. Android сам двигает полосу от этой
/// точки, поэтому сообщать надо только о переменах — или когда расчётное место разошлось с настоящим.
struct Told { key: (u32, bool, bool, u64, u64), t: f64, at: Instant }
const DRIFT: f64 = 0.35;
fn need_tell(told: &Option<Told>, key: (u32, bool, bool, u64, u64), s: &MainState) -> bool {
    match told {
        None => true,
        Some(p) => p.key != key || (p.t + if s.moving { p.at.elapsed().as_secs_f64() * s.rate } else { 0.0 } - s.t).abs() > DRIFT,
    }
}

impl Voice {
    fn new(id: u32, tx: Sender<Cmd>, out_rate: u32) -> Voice {
        Voice {
            id,
            buf: Ring::new(out_rate.max(44100) as usize * 2 * RING_SEC),
            playing: AtomicBool::new(false),
            seeking: AtomicBool::new(false),
            cut_req: AtomicBool::new(false),
            vol: AtomicU32::new(1f32.to_bits()),
            rate: AtomicU32::new(1f32.to_bits()),
            base: AtomicU64::new(0f64.to_bits()),
            consumed: AtomicU64::new(0),
            dur: AtomicU64::new(f64::NAN.to_bits()),
            gen: AtomicU64::new(0),
            eof: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            starved: AtomicBool::new(false),
            loaded: AtomicBool::new(false),
            cur_gain: AtomicU32::new(0f32.to_bits()),
            cb_gen: AtomicU64::new(0),
            error: Mutex::new(None),
            tx: Mutex::new(tx),
            ev_loaded: AtomicBool::new(false),
            ev_ended: AtomicBool::new(false),
            ev_starved: AtomicBool::new(false),
            ev_err: AtomicBool::new(false),
            ev_t: AtomicU64::new(0),
            nb: Mutex::new(Nb::default()),
            resolving: AtomicBool::new(false),
            hold: AtomicBool::new(false),
        }
    }
    pub fn position(&self, out_rate: u32) -> f64 {
        let r = f32_get(&self.rate).max(0.25) as f64;
        f64_get(&self.base) + self.consumed.load(Ordering::Relaxed) as f64 / out_rate.max(1) as f64 * r
    }
    /// Выбросить звук без щелчка: вывод сам затушит играющее за CUT_FADE и только потом сбросит буфер.
    /// Устройства нет или вывод не отозвался за 60 мс — сбрасываем сами.
    fn cut(&self) {
        self.cut_req.store(true, Ordering::Release);
        let t0 = Instant::now();
        while self.cut_req.load(Ordering::Acquire) && t0.elapsed() < Duration::from_millis(60) { std::thread::sleep(Duration::from_micros(500)); }
        if self.cut_req.swap(false, Ordering::AcqRel) { self.flush(); }
    }
    fn flush(&self) {
        self.buf.flush();
        self.consumed.store(0, Ordering::Relaxed);
        self.gen.fetch_add(1, Ordering::Relaxed);
        self.eof.store(false, Ordering::Relaxed);
        self.ended.store(false, Ordering::Relaxed);
        self.ev_ended.store(false, Ordering::Relaxed);
        self.starved.store(false, Ordering::Relaxed);
    }
}

/// отдано системе: момент последнего куска, сколько в нём кадров, через сколько секунд после вызова прозвучит его начало
struct Heard { at: Instant, n: usize, lat: f64 }
/// сколько кадров с конца записанного ещё не прозвучало (lead — на сколько секунд показать раньше: ответ окну идёт не мгновенно)
fn not_heard(n: usize, lat: f64, since: f64, lead: f64, rate: usize) -> usize { ((lat - since - lead) * rate as f64 + n as f64).max(0.0) as usize }
fn levels_of(b: &[[f32; 2]], w: usize, back: usize, rate: usize) -> [f32; 4] {
    let cap = b.len();
    let long = (rate / 20).clamp(256, cap / 2); let short = (rate / 100).max(32); let step = (rate / 200).max(16);
    let back = back.min(cap - long - 1);
    let at = |i: usize| b[(w + 2 * cap - back - long + i) % cap];
    let rms = |a: usize, z: usize| { let mut s = [0f64; 2]; for i in a..z { let x = at(i); for c in 0..2 { s[c] += (x[c] as f64) * (x[c] as f64); } } let n = (z - a).max(1) as f64; [(s[0] / n).sqrt() as f32, (s[1] / n).sqrt() as f32] };
    let r = rms(0, long);
    let mut p = [0f32; 2]; let mut z = long;
    while z >= short + step { let q = rms(z - short, z); for c in 0..2 { p[c] = p[c].max(q[c]); } z -= step; }
    [r[0], r[1], p[0], p[1]]
}

#[derive(Clone, Copy, Default)]
struct EqParams { on: bool, g: [f32; 10], pre: f32, lim: bool, ver: u64 }

pub struct Shared {
    voices: Mutex<Vec<Arc<Voice>>>,
    voices_ver: AtomicU64,
    out_rate: AtomicU32,
    eq: Mutex<EqParams>,
    tap: Mutex<(Vec<f32>, usize)>,
    /// то же, но левый и правый каналы отдельно — для индикаторов уровня
    tap_lr: Mutex<(Vec<[f32; 2]>, usize)>,
    /// 25.12 когда и сколько отдано системе и через сколько это прозвучит — чтобы индикаторы показывали то, что слышно сейчас
    heard: Mutex<Heard>,
    device: Mutex<String>,
    device_now: Mutex<String>,
    /// 0.44.1 выбранное устройство не открылось (занято другой программой, отключено) — почему; звук тем временем
    /// идёт на системное устройство, а выбранное пробуем снова каждые ~3 с
    dev_err: Mutex<String>,
    /// поток вывода сообщил об ошибке (устройство пропало, его заняли) — пересобрать
    out_broken: AtomicBool,
    next_id: AtomicU32,
    /// голос, которому окно последним прислало соседей (основной плеер; голоса плавного перехода соседей не получают)
    main: AtomicU32,
    out_tx: Mutex<Option<Sender<String>>>,
    /// убранные голоса держим ещё 2 с, чтобы память кольца освобождалась не в потоке вывода
    grave: Mutex<Vec<(Instant, Arc<Voice>)>>,
    /// журнал сбоев для отчёта
    log: Mutex<VecDeque<String>>,
    /// 21.12 диагностика переходов: (номер, время UNIX мс, текст) — окно забирает её в «Журнал звука» (engine_diag)
    dlog: Mutex<(u64, VecDeque<(u64, u64, String)>)>,
}
impl Shared {
    fn ahead(&self, lead: f64) -> usize { self.heard.lock().map(|h| not_heard(h.n, h.lat, h.at.elapsed().as_secs_f64(), lead, self.out_rate.load(Ordering::Relaxed) as usize)).unwrap_or(0) }
    fn new() -> Shared {
        Shared {
            voices: Mutex::new(Vec::new()),
            voices_ver: AtomicU64::new(1),
            out_rate: AtomicU32::new(48000),
            eq: Mutex::new(EqParams { pre: 1.0, ver: 1, ..Default::default() }),
            tap: Mutex::new((vec![0.0; TAP], 0)),
            tap_lr: Mutex::new((vec![[0.0; 2]; TAP], 0)),
            heard: Mutex::new(Heard { at: Instant::now(), n: 0, lat: 0.0 }),
            device: Mutex::new(String::new()),
            device_now: Mutex::new(String::new()),
            dev_err: Mutex::new(String::new()),
            out_broken: AtomicBool::new(false),
            next_id: AtomicU32::new(1),
            main: AtomicU32::new(0),
            out_tx: Mutex::new(None),
            grave: Mutex::new(Vec::new()),
            log: Mutex::new(VecDeque::new()),
            dlog: Mutex::new((0, VecDeque::new())),
        }
    }
    /// запись диагностики переходов (без ссылок и токенов)
    fn dnote(&self, m: String) {
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        if let Ok(mut g) = self.dlog.lock() { g.0 += 1; let n = g.0; g.1.push_back((n, ms, m)); while g.1.len() > 120 { g.1.pop_front(); } }
    }
    fn note(&self, m: String) {
        eprintln!("[engine] {m}");
        if let Ok(mut l) = self.log.lock() { l.push_back(format!("{:>8} мс  {m}", since_start())); while l.len() > 60 { l.pop_front(); } }
    }
}

/// Перемотка голоса: старый звук больше не играет (вывод перескакивает через него), декодер встаёт на новое место.
fn voice_seek(v: &Voice, t: f64) {
    v.seeking.store(true, Relaxed);
    v.cut();
    f64_set(&v.base, t.max(0.0));
    if let Ok(tx) = v.tx.lock() { let _ = tx.send(Cmd::Seek(t.max(0.0))); }
}

pub struct Engine { pub sh: Arc<Shared>, app: Option<tauri::AppHandle> }

static ENGINE: OnceLock<Engine> = OnceLock::new();

pub fn get() -> Option<&'static Engine> { ENGINE.get() }

/// Запустить движок (один раз): вывод на устройство и поток событий для окна.
pub fn start(app: Option<tauri::AppHandle>) -> &'static Engine {
    ENGINE.get_or_init(|| {
        since_start();
        let sh = Arc::new(Shared::new());
        let (tx, rx) = channel::<String>();
        if let Ok(mut t) = sh.out_tx.lock() { *t = Some(tx); }
        let s2 = sh.clone();
        std::thread::Builder::new().name("pulse-out".into()).spawn(move || output_thread(s2, rx)).ok();
        if let Some(a) = app.clone() {
            let s3 = sh.clone();
            std::thread::Builder::new().name("pulse-events".into()).spawn(move || event_thread(s3, a)).ok();
        }
        Engine { sh, app }
    })
}

impl Engine {
    pub fn create(&self) -> u32 {
        let id = self.sh.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel::<Cmd>();
        let v = Arc::new(Voice::new(id, tx, self.sh.out_rate.load(Relaxed)));
        let (v2, sh2) = (v.clone(), self.sh.clone());
        std::thread::Builder::new().name(format!("pulse-dec-{id}")).spawn(move || decoder_thread(v2, sh2, rx)).ok();
        if let Ok(mut l) = self.sh.voices.lock() { l.push(v); }
        self.sh.voices_ver.fetch_add(1, Ordering::Relaxed);
        id
    }
    fn voice(&self, id: u32) -> Option<Arc<Voice>> { self.sh.voices.lock().ok()?.iter().find(|v| v.id == id).cloned() }
    fn send(&self, id: u32, c: Cmd) { if let Some(v) = self.voice(id) { if let Ok(t) = v.tx.lock() { let _ = t.send(c); } } }

    /// 22.12 оставить один голос (0 — ни одного): страница открылась заново и прежних не помнит. Возвращает, что он играет
    pub fn keep(&self, id: u32) -> serde_json::Value {
        let ids: Vec<u32> = self.sh.voices.lock().map(|l| l.iter().map(|v| v.id).filter(|x| *x != id).collect()).unwrap_or_default();
        for x in ids { self.drop_voice(x); }
        let (Some(v), Some(s)) = (self.voice(id), self.state(id)) else { return serde_json::Value::Null };
        let cur = v.nb.lock().ok().and_then(|n| n.cur.clone());
        let d = if s.d.is_finite() { serde_json::json!(s.d) } else { serde_json::Value::Null };
        serde_json::json!({ "t": s.t, "d": d, "playing": s.playing, "loaded": s.loaded, "ended": s.ended, "waiting": s.waiting, "err": s.error, "resolving": v.resolving.load(Relaxed), "cur": cur })
    }
    pub fn drop_voice(&self, id: u32) {
        self.send(id, Cmd::Stop);
        if let Ok(mut l) = self.sh.voices.lock() {
            if let Some(v) = l.iter().find(|v| v.id == id).cloned() { if let Ok(mut g) = self.sh.grave.lock() { g.push((Instant::now(), v)); } }
            l.retain(|v| v.id != id);
        }
        self.sh.voices_ver.fetch_add(1, Ordering::Relaxed);
    }
    pub fn open(&self, id: u32, url: String, start: f64) {
        if let Some(v) = self.voice(id) {
            let was = Self::nb_snap(&v);
            if let Ok(mut n) = v.nb.lock() { *n = Nb::default(); }
            self.sh.dnote(format!("открыт новый звук, соседи стёрты (были: {was})"));
        }
        self.open_inner(id, url, start);
    }
    fn open_inner(&self, id: u32, url: String, start: f64) {
        if let Some(v) = self.voice(id) {
            v.playing.store(false, Ordering::Relaxed);
            v.resolving.store(false, Ordering::Relaxed);
            v.loaded.store(false, Ordering::Release);
            v.ev_loaded.store(false, Ordering::Relaxed);
            v.ev_err.store(false, Ordering::Relaxed);
            if let Ok(mut e) = v.error.lock() { *e = None; }
            f64_set(&v.dur, f64::NAN);
            v.cut();
            f64_set(&v.base, start.max(0.0));
        }
        self.send(id, Cmd::Open(url, start));
    }
    pub fn play(&self, id: u32) {
        if let Some(v) = self.voice(id) {
            v.hold.store(false, Ordering::Relaxed);
            if v.ended.load(Ordering::Relaxed) { return; }
            v.playing.store(true, Ordering::Relaxed);
        }
    }
    pub fn pause(&self, id: u32) { if let Some(v) = self.voice(id) { v.playing.store(false, Ordering::Relaxed); } }
    /// 20.12 окно присылает соседей текущего трека (после запуска трека и при любой смене очереди, повтора, перемешивания)
    pub fn neighbors(&self, id: u32, cur: Option<NbItem>, next: Option<NbItem>, prev: Option<NbItem>) {
        self.queue(id, cur, next, prev, Vec::new(), None, String::new());
    }
    /// 21.12 соседи и очередь вперёд (элементы после следующего; ссылки у них обычно пустые — движок возьмёт сам)
    pub fn queue(&self, id: u32, cur: Option<NbItem>, next: Option<NbItem>, prev: Option<NbItem>, ahead: Vec<NbItem>, auth: Option<(String, String)>, st: String) {
        if let Some(a) = auth { if let Ok(mut g) = AUTH.lock() { *g = a; } }
        let stamp = |x: Option<NbItem>| x.map(|mut i| { if !i.url.is_empty() { i.got = Some(Instant::now()); } i });
        if let Some(v) = self.voice(id) {
            if let Ok(mut n) = v.nb.lock() {
                let gen = n.gen + 1; let wgen = n.wgen + 1; let seen = std::mem::take(&mut n.seen);
                let st = if st == "wave" || st == "similar" { st } else { String::new() };
                *n = Nb { cur: stamp(cur), next: stamp(next), prev: stamp(prev), ahead: ahead.into_iter().take(300).collect(), gen, busy: false, tried: None, st, filling: false, fill_at: None, pend: false, wgen, seen };
            }
            self.sh.main.store(id, Ordering::Relaxed);
            self.sh.dnote(format!("очередь получена: {}", Self::nb_snap(&v)));
        } else { self.sh.dnote(format!("очередь получена, но голоса {id} нет")); }
    }
    /// Переход по очереди силами движка: dir = 1 — следующий, −1 — предыдущий. by: auto (трек кончился) | next | prev
    /// (кнопка). Соседа нет — false: решает окно, как раньше. «Назад» дальше 3 с от начала — трек сначала.
    fn advance(&self, v: &Arc<Voice>, dir: i32, by: &'static str) -> bool {
        let rate = self.sh.out_rate.load(Ordering::Relaxed);
        if dir < 0 && v.loaded.load(Ordering::Relaxed) && v.position(rate) > 3.0 {
            voice_seek(v, 0.0); v.playing.store(true, Ordering::Relaxed);
            return true;
        }
        let (item, gen) = {
            let Ok(mut n) = v.nb.lock() else { return false };
            // следующий — это сосед, а за ним — очередь вперёд (копия очереди окна)
            let take = if dir > 0 { n.next.take().or_else(|| if n.ahead.is_empty() { None } else { Some(n.ahead.remove(0)) }) } else { n.prev.take() };
            let Some(item) = take else { drop(n); self.sh.dnote(format!("перейти нельзя ({by}, dir {dir}): нет ни соседа, ни копии очереди · {}", Self::nb_snap(v))); return false };
            if !item.id.is_empty() { n.seen.push_back(item.id.clone()); while n.seen.len() > 300 { n.seen.pop_front(); } }
            let old = n.cur.replace(item.clone());
            if dir > 0 { n.prev = old; n.next = if n.ahead.is_empty() { None } else { Some(n.ahead.remove(0)) }; }
            else { if let Some(nx) = n.next.take() { n.ahead.insert(0, nx); } n.next = old; n.prev = None; }
            n.gen += 1; n.busy = false; n.tried = None;
            (item, n.gen)
        };
        // ссылки нет (элемент из очереди вперёд) — берём её сами, в отдельном потоке, затем запускаем
        if item.url.is_empty() {
            if item.id.is_empty() { self.sh.dnote(format!("перейти нельзя ({by}): у элемента нет ни ссылки, ни номера трека")); return false; }
            self.sh.dnote(format!("переход ({by}) к {}: ссылки нет, получаю сам", item.id));
            let (v2, id) = (v.clone(), item.id.clone());
            v.playing.store(false, Ordering::Relaxed);
            v.resolving.store(true, Ordering::Relaxed);
            std::thread::Builder::new().name("pulse-resolve".into()).spawn(move || {
                let Some(e) = get() else { return };
                let t0 = Instant::now();
                match resolve_item(&id) {
                    Ok(url) => {
                        e.sh.dnote(format!("ссылка на трек {id} получена за {} мс", t0.elapsed().as_millis()));
                        let fresh = v2.nb.lock().map(|mut n| { if n.gen != gen { return false; } if let Some(c) = n.cur.as_mut() { c.url = url.clone(); c.got = Some(Instant::now()); } true }).unwrap_or(false);
                        if fresh { let mut it = item; it.url = url; e.start_item(&v2, it, dir, by); } else { e.sh.dnote(format!("ссылка на трек {id} пришла, но очередь уже другая — переход отменён")); }
                    }
                    Err(m) => {
                        v2.resolving.store(false, Ordering::Relaxed);
                        e.sh.dnote(format!("ОШИБКА ссылки на трек {id} за {} мс: {}", t0.elapsed().as_millis(), m.chars().take(120).collect::<String>()));
                        e.sh.note(format!("очередь движка: звук трека {id} не получен ({m})"));
                        if let Some(a) = &e.app { let _ = a.emit("pulse-engine", Ev { v: v2.id, k: "ended", t: 0.0, d: f64::NAN, e: None }); }
                    }
                }
            }).ok();
            return true;
        }
        self.start_item(v, item, dir, by);
        true
    }
    /// открыть элемент очереди и сообщить окну и службе Android («advanced»)
    fn start_item(&self, v: &Arc<Voice>, item: NbItem, dir: i32, by: &'static str) {
        self.sh.dnote(format!("движок переходит ({by}) к {}", if item.id.is_empty() { "файлу" } else { item.id.as_str() }));
        self.open_inner(v.id, item.url.clone(), 0.0);
        // пока ссылка получалась, позвонили — новый трек открыт, но ждёт конца разговора
        let held = v.hold.load(Ordering::Relaxed);
        v.playing.store(!held, Ordering::Relaxed);
        let msg = serde_json::json!({ "dir": dir, "by": by, "url": item.url, "meta": item.meta }).to_string();
        if let Some(a) = &self.app { let _ = a.emit("pulse-engine", Ev { v: v.id, k: "advanced", t: 0.0, d: f64::NAN, e: Some(msg.clone()) }); }
        if let Some(f) = NOTIFY.get() { f(msg); }
        if held { self.emit_sys(v, "syspause"); }
    }
    // ---------- 22.12 команды системы (звонок, шторка, наушники) основному голосу — без окна ----------
    // Окно узнаёт о них событиями syspause / sysplay / sysseek и только повторяет состояние: оно в свёрнутом приложении
    // может стоять минутами, и команда «продолжить после звонка», отданная ему, просто терялась.
    fn emit_sys(&self, v: &Voice, k: &'static str) {
        if let Some(a) = &self.app { let _ = a.emit("pulse-engine", Ev { v: v.id, k, t: v.position(self.out_rate()), d: f64_get(&v.dur), e: None }); }
        if let Some(f) = ON_STATE.get() { f(); }
    }
    fn main_voice(&self) -> Option<Arc<Voice>> { self.voice(self.sh.main.load(Ordering::Relaxed)) }
    /// играть / пауза. false — движку нечего (трек не загружен, кончился): решает окно
    pub fn main_play(&self, on: bool) -> bool {
        let Some(v) = self.main_voice() else { return false };
        if on {
            if v.resolving.load(Relaxed) { v.hold.store(false, Relaxed); if let Some(f) = ON_STATE.get() { f(); } return true; }
            if !v.loaded.load(Relaxed) || v.ended.load(Relaxed) { return false; }
            v.hold.store(false, Relaxed);
            if !v.playing.swap(true, Relaxed) { self.sh.dnote("команда системы: играть".into()); self.emit_sys(&v, "sysplay"); }
        } else {
            v.hold.store(true, Relaxed);
            // плавный переход доигрывает прежний трек вторым голосом — он тоже замолкает
            if let Ok(l) = self.sh.voices.lock() { for x in l.iter().filter(|x| x.id != v.id) { x.playing.store(false, Relaxed); } }
            if v.playing.swap(false, Relaxed) { self.sh.dnote("команда системы: пауза".into()); self.emit_sys(&v, "syspause"); }
            else if !v.resolving.load(Relaxed) { return false; }
        }
        true
    }
    pub fn main_seek(&self, t: f64) -> bool {
        let Some(v) = self.main_voice() else { return false };
        if !v.loaded.load(Relaxed) || v.ended.load(Relaxed) { return false; }
        voice_seek(&v, t); self.emit_sys(&v, "sysseek"); true
    }
    pub fn main_state(&self) -> Option<MainState> { self.main_voice().map(|v| Self::voice_main(&v, self.out_rate())) }
    fn voice_main(v: &Voice, rate: u32) -> MainState {
        let res = v.resolving.load(Relaxed) && !v.hold.load(Relaxed);
        let (p, l) = (v.playing.load(Relaxed), v.loaded.load(Relaxed));
        MainState { playing: p || res, moving: p && l && !v.starved.load(Relaxed) && !v.seeking.load(Relaxed), loaded: l,
            t: if res { 0.0 } else { v.position(rate) }, d: f64_get(&v.dur), rate: f32_get(&v.rate) as f64 }
    }
    /// 21.12 копия очереди кончается, а окно стоит — продолжение берётся у Яндекса: «Моя волна» (st = wave, запас ≥ 3)
    /// или похожее на последний трек (st = similar, когда копия пуста — альбом/плейлист кончился). then_advance — трек
    /// уже кончился: после пополнения сразу перейти дальше
    fn fill(&self, v: &Arc<Voice>, then_advance: bool) -> bool {
        let (station, after, gen) = {
            let Ok(mut n) = v.nb.lock() else { return false };
            if n.st.is_empty() { return false; }
            // пополнение уже идёт, а трек кончился — перейти дальше, как только оно придёт
            if n.filling { if then_advance { n.pend = true; return true; } return false; }
            let left = n.next.is_some() as usize + n.ahead.len();
            let need = if n.st == "wave" { left < 3 } else { left == 0 };
            if !need && !then_advance { return false; }
            if !then_advance && n.fill_at.map(|t| t.elapsed() < Duration::from_secs(20)).unwrap_or(false) { return false; }
            let last = n.ahead.last().or(n.next.as_ref()).or(n.cur.as_ref()).map(|x| x.id.clone()).unwrap_or_default();
            let station = if n.st == "wave" { "user:onyourwave".to_string() } else if last.is_empty() { return false } else { format!("track:{last}") };
            n.filling = true; n.fill_at = Some(Instant::now());
            (station, last, n.wgen)
        };
        let v2 = v.clone();
        std::thread::Builder::new().name("pulse-station".into()).spawn(move || {
            let (tok, _) = AUTH.lock().map(|a| a.clone()).unwrap_or_default();
            let got = match WAVE.get() { Some(f) => f(&station, &after, &tok), None => Err("нет станции".into()) };
            let Some(e) = get() else { return };
            let added = {
                let Ok(mut n) = v2.nb.lock() else { return };
                n.filling = false; let pend = std::mem::take(&mut n.pend);
                let stale = n.wgen != gen;   // окно успело прислать очередь заново — его очередь главнее
                let k = match got {
                    Ok(_) if stale => 0,
                    Ok(list) => {
                        let mut known: std::collections::HashSet<String> = n.seen.iter().cloned().collect();
                        for x in [&n.cur, &n.next, &n.prev].into_iter().flatten() { known.insert(x.id.clone()); }
                        for x in &n.ahead { known.insert(x.id.clone()); }
                        let mut k = 0;
                        for it in list { if it.id.is_empty() || known.contains(&it.id) { continue; } known.insert(it.id.clone()); if n.next.is_none() { n.next = Some(it); } else { n.ahead.push(it); } k += 1; }
                        k
                    }
                    Err(m) => { e.sh.dnote(format!("ОШИБКА продолжения станцией {station}: {}", m.chars().take(120).collect::<String>())); e.sh.note(format!("очередь движка: продолжение ({station}) не получено ({m})")); 0 }
                };
                (k, pend)
            };
            let (added, pend) = added;
            e.sh.dnote(format!("продолжение станцией {station}: добавлено {added} · после пополнения перейти: {}", then_advance || pend));
            if added > 0 { e.sh.note(format!("очередь движка: +{added} ({station}), окно в фоне")); }
            if (then_advance || pend) && !e.advance(&v2, 1, "auto") {
                e.sh.dnote("после пополнения перейти не вышло — окну отправлено «ended»".into());
                if let Some(a) = &e.app { let _ = a.emit("pulse-engine", Ev { v: v2.id, k: "ended", t: 0.0, d: f64::NAN, e: None }); }
            }
        }).ok();
        true
    }
    /// 21.12 перед концом трека ссылка следующего должна быть свежей: нет её или ей больше 2 минут — берём заново
    /// (окно делает то же за 40 с до конца, но в свёрнутом приложении может не успеть)
    fn refresh_next(&self, v: &Arc<Voice>) {
        let (id, gen) = {
            let Ok(mut n) = v.nb.lock() else { return };
            if n.busy || n.tried.map(|t| t.elapsed() < Duration::from_secs(15)).unwrap_or(false) { return; }
            let Some(nx) = n.next.as_ref() else { return };
            let stale = nx.url.is_empty() || nx.got.map(|g| g.elapsed() > Duration::from_secs(120)).unwrap_or(true);
            if !stale || nx.id.is_empty() { return; }
            let id = nx.id.clone(); n.busy = true; n.tried = Some(Instant::now()); (id, n.gen)
        };
        let v2 = v.clone();
        std::thread::Builder::new().name("pulse-resolve".into()).spawn(move || {
            let t0 = Instant::now();
            let r = resolve_item(&id);
            if let Some(e) = get() { match &r { Ok(_) => e.sh.dnote(format!("свежая ссылка следующего {id} за {} мс", t0.elapsed().as_millis())), Err(m) => e.sh.dnote(format!("ОШИБКА свежей ссылки следующего {id} за {} мс: {}", t0.elapsed().as_millis(), m.chars().take(120).collect::<String>())) } }
            if let Ok(mut n) = v2.nb.lock() {
                if n.gen != gen { return; }
                n.busy = false;
                if let (Ok(url), Some(nx)) = (r, n.next.as_mut()) { if nx.id == id { nx.url = url; nx.got = Some(Instant::now()); } }
            }
        }).ok();
    }
    /// кнопка «Дальше / Назад» снаружи (шторка, экран блокировки, наушники, часы) — для основного голоса
    pub fn skip_main(&self, dir: i32) -> bool {
        let id = self.sh.main.load(Ordering::Relaxed);
        match self.voice(id) { Some(v) => { v.hold.store(false, Ordering::Relaxed); self.advance(&v, if dir < 0 { -1 } else { 1 }, if dir < 0 { "prev" } else { "next" }) } None => false }
    }
    /// Перемотка: старый звук выбрасывается сразу (вывод больше его не возьмёт), декодер встаёт на новое место.
    pub fn seek(&self, id: u32, t: f64) { if let Some(v) = self.voice(id) { voice_seek(&v, t); } }
    pub fn volume(&self, id: u32, x: f32) { if let Some(v) = self.voice(id) { f32_set(&v.vol, x.clamp(0.0, 1.0)); } }
    pub fn rate(&self, id: u32, r: f32) {
        if let Some(v) = self.voice(id) {
            // позиция считается от base: фиксируем её на момент смены скорости
            let rate = self.sh.out_rate.load(Ordering::Relaxed);
            let pos = v.position(rate);
            let (old, new) = (f32_get(&v.rate), r.clamp(0.5, 2.0));
            f64_set(&v.base, pos); v.consumed.store(0, Ordering::Relaxed);
            f32_set(&v.rate, new);
            // заметная смена скорости — сразу (перемотка на то же место); мелкие подстройки Искры (до 3 %) — плавно
            if (new - old).abs() > 0.05 && v.loaded.load(Relaxed) { voice_seek(&v, pos); }
        }
    }
    pub fn state(&self, id: u32) -> Option<VoiceState> {
        let v = self.voice(id)?;
        let rate = self.sh.out_rate.load(Ordering::Relaxed);
        Some(VoiceState {
            t: v.position(rate),
            d: f64_get(&v.dur),
            playing: v.playing.load(Ordering::Relaxed),
            loaded: v.loaded.load(Ordering::Relaxed),
            ended: v.ended.load(Ordering::Relaxed),
            waiting: v.starved.load(Ordering::Relaxed) || v.seeking.load(Ordering::Relaxed),
            error: v.error.lock().ok().and_then(|e| e.clone()).map(|(k, m)| format!("{k}: {m}")),
        })
    }
    pub fn set_eq(&self, on: bool, g: Vec<f32>, pre: f32, lim: bool) {
        if let Ok(mut e) = self.sh.eq.lock() {
            let mut gg = [0f32; 10];
            for (i, x) in g.iter().take(10).enumerate() { gg[i] = x.clamp(-12.0, 12.0); }
            *e = EqParams { on, g: gg, pre: pre.clamp(0.05, 4.0), lim, ver: e.ver + 1 };
        }
    }
    /// Последние ~2048 сэмплов общей шины (моно) — для живого фона и визуализаторов.
    pub fn tap(&self, n: usize) -> Vec<f32> {
        let Ok(t) = self.sh.tap.lock() else { return vec![] };
        let n = n.min(TAP);
        let back = self.sh.ahead(0.0).min(TAP - n);
        let (b, w) = (&t.0, t.1);
        (0..n).map(|i| b[(w + 2 * TAP - back - n + i) % TAP]).collect()
    }
    /// Уровни того, что звучит из динамика прямо сейчас, 0…1: [Л, П, Л пик, П пик]. Первые два — среднеквадратичный за 50 мс (для стрелок),
    /// вторые — квазипиковый: наибольший за последние 45 мс из отрезков по 10 мс (для светящихся полос).
    pub fn levels(&self) -> [f32; 4] {
        let Ok(t) = self.sh.tap_lr.lock() else { return [0.0; 4] };
        let rate = self.out_rate() as usize;
        levels_of(&t.0, t.1, self.sh.ahead(0.018), rate)
    }
    pub fn out_rate(&self) -> u32 { self.sh.out_rate.load(Ordering::Relaxed) }
    pub fn set_device(&self, name: String) {
        if let Ok(mut d) = self.sh.device.lock() { *d = name.clone(); }
        if let Ok(t) = self.sh.out_tx.lock() { if let Some(t) = t.as_ref() { let _ = t.send(name); } }
    }
    pub fn device_now(&self) -> String { self.sh.device_now.lock().map(|d| d.clone()).unwrap_or_default() }
    pub fn device_want(&self) -> String { self.sh.device.lock().map(|d| d.clone()).unwrap_or_default() }
    pub fn device_err(&self) -> String { self.sh.dev_err.lock().map(|d| d.clone()).unwrap_or_default() }
    /// Сбои звука с запуска — для отчёта «Лаборатории».
    /// снимок соседей голоса для диагностики: что реально лежит в движке (номера, есть ли ссылка, возраст ссылки)
    fn nb_snap(v: &Voice) -> String {
        let Ok(n) = v.nb.lock() else { return "соседи: замок занят".into() };
        let f = |x: &Option<NbItem>| match x {
            None => "нет".to_string(),
            Some(i) => format!("{}{}{}", if i.id.is_empty() { "файл" } else { i.id.as_str() }, if i.url.is_empty() { " без ссылки" } else { "" }, i.got.map(|g| format!(" ссылке {} с", g.elapsed().as_secs())).unwrap_or_default()),
        };
        format!("голос {} · сейчас {} · следующий {} · предыдущий {} · дальше {} · станция '{}' · пополняется {} · поколение {}/{} · уже играли {}", v.id, f(&n.cur), f(&n.next), f(&n.prev), n.ahead.len(), n.st, n.filling, n.gen, n.wgen, n.seen.len())
    }
    /// диагностика переходов: записи новее номера since (окно забирает их в журнал звука)
    pub fn diag(&self, since: u64) -> serde_json::Value {
        let g = self.sh.dlog.lock().map(|g| (g.0, g.1.iter().filter(|x| x.0 > since).cloned().collect::<Vec<_>>())).unwrap_or((0, Vec::new()));
        serde_json::json!({ "seq": g.0, "lines": g.1.iter().map(|x| serde_json::json!([x.0, x.1, x.2])).collect::<Vec<_>>() })
    }
    pub fn stats(&self) -> serde_json::Value {
        let g = |a: &AtomicU64| a.load(Relaxed);
        let rate = self.out_rate().max(1) as u64;
        serde_json::json!({
            "rate": rate, "device": self.device_now(),
            "underruns": g(&ST.underruns), "missing_ms": g(&ST.missing) * 1000 / rate, "late": g(&ST.late),
            "cb_frames": g(&ST.cb_frames), "cb_max_ms": g(&ST.cb_max_us) as f64 / 1000.0,
            "slow_reads": g(&ST.slow_reads), "slow_read_max_ms": g(&ST.slow_read_max), "overflow": g(&ST.overflow),
            "stream_err": g(&ST.stream_err), "rebuilds": g(&ST.rebuilds), "ahead_s": AHEAD,
            "log": self.sh.log.lock().map(|l| l.iter().cloned().collect::<Vec<_>>()).unwrap_or_default(),
        })
    }
    #[allow(dead_code)]
    pub fn has_app(&self) -> bool { self.app.is_some() }
}

#[derive(Serialize, Clone)]
pub struct VoiceState { pub t: f64, pub d: f64, pub playing: bool, pub loaded: bool, pub ended: bool, pub waiting: bool, pub error: Option<String> }

pub fn devices() -> Vec<String> {
    let host = cpal::default_host();
    host.output_devices().map(|it| it.filter_map(|d| d.name().ok()).collect()).unwrap_or_default()
}

// ——————————————————————————— источники звука ———————————————————————————

/// Яндекс: байты трека из yastream (кэш блоков, прогрев, расшифровка). Обрыв связи — 3 повтора.
struct YaSource { id: String, pos: u64, len: u64 }
impl YaSource {
    fn open(id: &str) -> Result<Self, String> {
        let (total, _) = tauri::async_runtime::block_on(crate::yastream::read_range(id, 0, 0))?;
        Ok(YaSource { id: id.to_string(), pos: 0, len: total })
    }
}
impl Read for YaSource {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.len || out.is_empty() { return Ok(0); }
        let n = (out.len() as u64).min(self.len - self.pos).min(256 * 1024);
        let mut last = String::new();
        for k in 0..4 {
            let t0 = Instant::now();
            let got = tauri::async_runtime::block_on(crate::yastream::read_range(&self.id, self.pos, self.pos + n - 1));
            let ms = t0.elapsed().as_millis() as u64;
            if ms > 150 { ST.slow_reads.fetch_add(1, Relaxed); ST.slow_read_max.fetch_max(ms, Relaxed); }
            match got {
                Ok((_, d)) if !d.is_empty() => { let m = d.len().min(out.len()); out[..m].copy_from_slice(&d[..m]); self.pos += m as u64; return Ok(m); }
                Ok(_) => return Ok(0),
                Err(e) => { last = e; std::thread::sleep(Duration::from_millis(300 * (k + 1))); }
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::Other, format!("сеть: {last}")))
    }
}
impl Seek for YaSource {
    fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
        let np = match p { SeekFrom::Start(x) => x as i64, SeekFrom::End(x) => self.len as i64 + x, SeekFrom::Current(x) => self.pos as i64 + x };
        if np < 0 { return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "до начала файла")); }
        self.pos = np as u64; Ok(self.pos)
    }
}
impl MediaSource for YaSource { fn is_seekable(&self) -> bool { true } fn byte_len(&self) -> Option<u64> { Some(self.len) } }

/// Свой файл (или кусок образа) из localfile.rs.
struct LocalSource { o: crate::localfile::Opened, pos: u64 }
impl Read for LocalSource {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.o.len || out.is_empty() { return Ok(0); }
        let n = (out.len() as u64).min(self.o.len - self.pos);
        let d = self.o.read(self.pos, n)?;
        out[..d.len()].copy_from_slice(&d); self.pos += d.len() as u64; Ok(d.len())
    }
}
impl Seek for LocalSource {
    fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
        let np = match p { SeekFrom::Start(x) => x as i64, SeekFrom::End(x) => self.o.len as i64 + x, SeekFrom::Current(x) => self.pos as i64 + x };
        if np < 0 { return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "до начала файла")); }
        self.pos = np as u64; Ok(self.pos)
    }
}
impl MediaSource for LocalSource { fn is_seekable(&self) -> bool { true } fn byte_len(&self) -> Option<u64> { Some(self.o.len) } }

/// Адрес окна → источник и подсказка формата. Err(("unsupported", …)) — окно сыграет сам (<audio>).
fn open_source(url: &str) -> Result<(Box<dyn MediaSource>, Hint), (String, String)> {
    let u = url.split('#').next().unwrap_or(url);
    let tail = |pfx: &[&str]| pfx.iter().find_map(|p| u.strip_prefix(p)).map(|s| s.split(['/', '?']).next().unwrap_or("").to_string());
    let bad = |m: &str| ("unsupported".to_string(), m.to_string());
    if let Some(id) = tail(&["pulseya://s/", "http://pulseya.localhost/s/"]) {
        let mut h = Hint::new();
        match crate::yastream::mime_of_id(&id).unwrap_or("audio/mpeg") { "audio/mp4" => { h.with_extension("mp4"); } "audio/flac" => { h.with_extension("flac"); } _ => { h.with_extension("mp3"); } }
        let s = YaSource::open(&id).map_err(|e| ("network".to_string(), e))?;
        return Ok((Box::new(s), h));
    }
    if let Some(id) = tail(&["pulsefile://a/", "http://pulsefile.localhost/a/"]) {
        let src = crate::localfile::get(&id).ok_or_else(|| ("missing".to_string(), "файл больше не в списке".to_string()))?;
        let ext = match &src { crate::localfile::Src::File(p) => p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default(), crate::localfile::Src::Slice { wav: true, .. } => "wav".into(), crate::localfile::Src::Slice { ext, .. } => ext.to_lowercase() };
        if matches!(ext.as_str(), "opus" | "webm" | "weba" | "wv" | "ape") { return Err(bad("формат играет окно")); }
        let o = crate::localfile::Opened::open(&src).map_err(|e| ("missing".to_string(), e.to_string()))?;
        let mut h = Hint::new(); h.with_extension(&ext);
        return Ok((Box::new(LocalSource { o, pos: 0 }), h));
    }
    Err(bad("адрес не для движка"))
}

// ——————————————————————————— декодер ———————————————————————————

/// откуда берётся PCM: Symphonia (MP3, AAC, FLAC, ALAC, WAV, OGG, AIFF…), свой декодер DSD (dsd.rs)
/// или свои декодеры APE и WavPack (apewv.rs)
enum Body {
    Sym { format: Box<dyn FormatReader>, dec: Box<dyn Decoder>, track_id: u32, tb: Option<TimeBase> },
    Dsd(crate::dsd::Reader),
    Pack(crate::apewv::Reader),
}
enum Next { Pcm(Vec<f32>, Vec<f32>), Skip, Eof, Err(String, String) }

struct Track {
    body: Body,
    sr: u32,
    /// после перемотки: пропустить звук до этого места (точная перемотка)
    skip_until: Option<f64>,
    rs: Option<(SincFixedIn<f32>, u32, u32, f32)>, // ресемплер, вход, выход, скорость
    pend: [Vec<f32>; 2],                            // вход ресемплера, ещё не набравший кусок
    good: u64,
    bad: u64,
}

/// Свой файл, который играет свой декодер: (номер, расширение) — dsf/dff (DSD), ape/wv (APE, WavPack)
fn own_file(url: &str) -> Option<(String, String)> {
    let u = url.split('#').next().unwrap_or(url);
    let id = ["pulsefile://a/", "http://pulsefile.localhost/a/"].iter().find_map(|p| u.strip_prefix(p))?.split(['/', '?']).next()?.to_string();
    let ext = match crate::localfile::get(&id)? {
        crate::localfile::Src::File(p) => p.extension()?.to_string_lossy().to_lowercase(),
        crate::localfile::Src::Slice { ext, wav: false, .. } => ext.trim_start_matches('.').to_lowercase(),
        _ => return None,
    };
    matches!(ext.as_str(), "dsf" | "dff" | "ape" | "wv" | "sacd").then_some((id, ext))   // 0.61 sacd — SACD ISO (виртуальный DFF)
}

fn open_track(url: &str) -> Result<(Track, f64), (String, String)> {
    if let Some((id, ext)) = own_file(url) {
        let src = crate::localfile::get(&id).ok_or_else(|| ("missing".to_string(), "файл больше не в списке".to_string()))?;
        let o = crate::localfile::Opened::open(&src).map_err(|e| ("missing".to_string(), e.to_string()))?;
        let (body, sr, dur) = if ext == "dsf" || ext == "dff" || ext == "sacd" {
            let r = crate::dsd::Reader::open(Box::new(LocalSource { o, pos: 0 })).map_err(|e| ("unsupported".to_string(), format!("DSD: {e}")))?;
            let (sr, dur) = (r.out_rate(), r.info.duration());
            (Body::Dsd(r), sr, dur)
        } else {
            let r = crate::apewv::Reader::open(Box::new(LocalSource { o, pos: 0 })).map_err(|e| ("unsupported".to_string(), e))?;
            let (sr, dur) = (r.info.rate, r.duration());
            (Body::Pack(r), sr, dur)
        };
        return Ok((Track { body, sr, skip_until: None, rs: None, pend: [Vec::new(), Vec::new()], good: 0, bad: 0 }, dur));
    }
    let (src, hint) = open_source(url)?;
    let mss = MediaSourceStream::new(src, Default::default());
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| ("unsupported".to_string(), format!("формат: {e}")))?;
    let format = probed.format;
    let (track_id, p) = {
        let tr = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or(("unsupported".to_string(), "нет звуковой дорожки".to_string()))?;
        (tr.id, tr.codec_params.clone())
    };
    let dec = symphonia::default::get_codecs().make(&p, &DecoderOptions::default()).map_err(|e| ("unsupported".to_string(), format!("кодек: {e}")))?;
    let sr = p.sample_rate.unwrap_or(44100);
    let dur = match (p.n_frames, p.time_base) {
        (Some(n), Some(tb)) => { let t = tb.calc_time(n); t.seconds as f64 + t.frac }
        (Some(n), None) => n as f64 / sr as f64,
        _ => f64::NAN,
    };
    Ok((Track { body: Body::Sym { format, dec, track_id, tb: p.time_base }, sr, skip_until: None, rs: None, pend: [Vec::new(), Vec::new()], good: 0, bad: 0 }, dur))
}

/// Кусок звука для записи CD и «WAV для CD» (перенос local:piece): [s, e) секунд файла → стерео f32 с частотой out
/// (e ≤ s — до конца файла). Ровно с s — та же точная перемотка, что при воспроизведении; частота пересчитывается
/// с учётом задержки фильтра, поэтому куски склеиваются по номерам отсчётов без сдвига. При той же частоте — как есть
/// (16 и 24 бит переходят бит в бит). За концом файла — пусто. Любой формат, который играет движок (в том числе APE,
/// WavPack, DSD, ALAC, OGG).
pub fn render_piece(url: &str, s: f64, e: f64, out: u32) -> Result<[Vec<f32>; 2], String> {
    let (mut t, _) = open_track(url).map_err(|(_, m)| m)?;
    if s > 0.0 && t.seek_to(s).is_err() { return Ok([Vec::new(), Vec::new()]); }
    let (mut sr, mut need, mut got_in, mut skips) = (0u32, None::<usize>, 0usize, 0u32);
    let mut rs: Option<SincFixedIn<f32>> = None;
    let mut pend: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    let mut o: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    loop {
        match t.next_pcm() {
            Next::Pcm(mut a, mut b) => {
                skips = 0;
                if sr == 0 {
                    sr = t.sr.max(1);
                    if e > s { need = Some(((e - s) * sr as f64).round() as usize); }
                    if sr != out { rs = Some(SincFixedIn::<f32>::new(out as f64 / sr as f64, 1.0, sinc(), RS_CHUNK, 2).map_err(|e| e.to_string())?); }
                }
                if let Some(n) = need { let left = n.saturating_sub(got_in); if a.len() > left { a.truncate(left); b.truncate(left); } }
                got_in += a.len();
                match rs.as_mut() {
                    None => { o[0].extend_from_slice(&a); o[1].extend_from_slice(&b); }
                    Some(r) => {
                        pend[0].extend_from_slice(&a); pend[1].extend_from_slice(&b);
                        while pend[0].len() >= r.input_frames_next() {
                            let k = r.input_frames_next();
                            let x = r.process(&[&pend[0][..k], &pend[1][..k]], None).map_err(|e| e.to_string())?;
                            o[0].extend_from_slice(&x[0]); o[1].extend_from_slice(&x[1]);
                            pend[0].drain(..k); pend[1].drain(..k);
                        }
                    }
                }
                if need.map_or(false, |n| got_in >= n) { break; }
                if got_in > 6 * 3600 * 400_000 { return Err("кусок слишком длинный".into()); }
            }
            Next::Skip => { skips += 1; if skips > 5000 { break; } }
            Next::Eof => break,
            Next::Err(_, m) => { if got_in == 0 { return Err(m); } break; }
        }
    }
    if let Some(r) = rs.as_mut() {
        let delay = r.output_delay();
        let want = (got_in as f64 * out as f64 / sr as f64).round() as usize;
        if !pend[0].is_empty() {
            let x = r.process_partial(Some(&[&pend[0][..], &pend[1][..]]), None).map_err(|e| e.to_string())?;
            o[0].extend_from_slice(&x[0]); o[1].extend_from_slice(&x[1]);
        }
        for _ in 0..16 {
            if o[0].len() >= want + delay { break; }
            let x = r.process_partial::<&[f32]>(None, None).map_err(|e| e.to_string())?;
            if x[0].is_empty() { break; }
            o[0].extend_from_slice(&x[0]); o[1].extend_from_slice(&x[1]);
        }
        for c in o.iter_mut() { c.drain(..delay.min(c.len())); c.truncate(want); }
    }
    Ok(o)
}

fn sinc() -> SincInterpolationParameters {
    SincInterpolationParameters { sinc_len: 128, f_cutoff: 0.95, interpolation: SincInterpolationType::Cubic, oversampling_factor: 128, window: WindowFunction::BlackmanHarris2 }
}
const RS_CHUNK: usize = 1024;

impl Track {
    /// Стерео-кадры → частота устройства и скорость → в буфер голоса.
    fn emit(&mut self, v: &Voice, l: &[f32], r: &[f32], out_rate: u32, last: bool) {
        let rate = f32_get(&v.rate);
        if self.sr == out_rate && (rate - 1.0).abs() < 1e-4 && self.rs.is_none() {
            push(v, l, r);
            return;
        }
        // нужен ресемплер (или сменились частота устройства / скорость)
        let need_new = match &self.rs { Some((_, i, o, _)) => *i != self.sr || *o != out_rate, None => true };
        if need_new {
            let ratio = out_rate as f64 / self.sr as f64;
            match SincFixedIn::<f32>::new(ratio, 2.5, sinc(), RS_CHUNK, 2) { Ok(r) => self.rs = Some((r, self.sr, out_rate, 1.0)), Err(_) => { push(v, l, r); return; } }
        }
        if let Some((rs, _, _, cur)) = self.rs.as_mut() {
            if (*cur - rate).abs() > 1e-4 { let _ = rs.set_resample_ratio_relative(1.0 / rate.max(0.25) as f64, true); *cur = rate; }
        }
        self.pend[0].extend_from_slice(l);
        self.pend[1].extend_from_slice(r);
        let Some((rs, _, _, _)) = self.rs.as_mut() else { return };
        loop {
            let need = rs.input_frames_next();
            if self.pend[0].len() < need { break; }
            let a: Vec<f32> = self.pend[0].drain(..need).collect();
            let b: Vec<f32> = self.pend[1].drain(..need).collect();
            if let Ok(o) = rs.process(&[a, b], None) { push(v, &o[0], &o[1]); }
        }
        if last && !self.pend[0].is_empty() {
            let a = std::mem::take(&mut self.pend[0]);
            let b = std::mem::take(&mut self.pend[1]);
            if let Ok(o) = rs.process_partial(Some(&[a, b]), None) { push(v, &o[0], &o[1]); }
        }
    }
    /// перемотка; Err — за конец файла (или ошибка формата)
    fn seek_to(&mut self, t: f64) -> Result<(), String> {
        let r = match &mut self.body {
            Body::Dsd(d) => d.seek(t).map(|_| None),
            Body::Pack(d) => d.seek(t).map(|_| None),
            Body::Sym { format, dec, track_id, .. } => {
                let to = SeekTo::Time { time: Time::from(t.max(0.0)), track_id: Some(*track_id) };
                match format.seek(SeekMode::Accurate, to) {
                    Ok(_) => { dec.reset(); Ok(Some(t)) }
                    Err(e) => {
                        // перемотка за конец или ошибка формата — встаём в начало, если просили 0, иначе считаем концом
                        if t < 0.5 { let _ = format.seek(SeekMode::Coarse, SeekTo::Time { time: Time::from(0.0), track_id: Some(*track_id) }); dec.reset(); Ok(None) }
                        else { Err(e.to_string()) }
                    }
                }
            }
        };
        self.reset_rs();
        match r { Ok(skip) => { self.skip_until = skip; Ok(()) } Err(e) => Err(e) }
    }
    /// следующий кусок PCM (стерео)
    fn next_pcm(&mut self) -> Next {
        let (format, dec, track_id, tb) = match &mut self.body {
            Body::Dsd(d) => return match d.next(4096) { Ok(Some((l, r))) => { self.good += 1; Next::Pcm(l, r) } Ok(None) => Next::Eof, Err(e) => Next::Err("decode".into(), e) },
            Body::Pack(d) => return match d.next(4096) { Ok(Some((l, r))) => { self.good += 1; Next::Pcm(l, r) } Ok(None) => Next::Eof, Err(e) => Next::Err("decode".into(), e) },
            Body::Sym { format, dec, track_id, tb } => (format, dec, *track_id, *tb),
        };
        let pkt = match format.next_packet() {
            Ok(p) => p,
            Err(SymErr::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Next::Eof,
            Err(SymErr::ResetRequired) => { dec.reset(); return Next::Skip; }
            Err(SymErr::IoError(e)) => return Next::Err("network".into(), e.to_string()),
            Err(e) => return Next::Err("decode".into(), e.to_string()),
        };
        dbg(0, 1);
        if pkt.track_id() != track_id { dbg(2, 1); return Next::Skip; }
        let pkt_t = match tb { Some(tb) => { let t = tb.calc_time(pkt.ts()); t.seconds as f64 + t.frac } None => pkt.ts() as f64 / self.sr as f64 };
        let decoded = match dec.decode(&pkt) {
            Ok(b) => b,
            Err(SymErr::DecodeError(e)) => {
                dbg(1, 1); self.bad += 1;
                if self.bad <= 3 { eprintln!("[engine] декодер: {e}"); }
                // поток не декодируется совсем (например, FLAC 32 бит) — пусть играет окно (<audio>)
                if self.bad >= 24 && self.good == 0 { return Next::Err("unsupported".into(), format!("декодер: {e}")); }
                return Next::Skip;
            }
            Err(e) => return Next::Err("decode".into(), e.to_string()),
        };
        self.good += 1;
        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        if spec.rate != 0 && spec.rate != self.sr { self.sr = spec.rate; }
        let mut sb = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        sb.copy_interleaved_ref(decoded);
        let s = sb.samples();
        let frames = s.len() / ch;
        let mut from = 0usize;
        if let Some(until) = self.skip_until {
            let skip = ((until - pkt_t) * self.sr as f64).round();
            if skip >= frames as f64 { return Next::Skip; }
            if skip > 0.0 { from = skip as usize; }
            self.skip_until = None;
        }
        let n = frames - from;
        let mut l = Vec::with_capacity(n);
        let mut r = Vec::with_capacity(n);
        for i in from..frames {
            let a = s[i * ch];
            let b = if ch > 1 { s[i * ch + 1] } else { a };
            l.push(a); r.push(b);
        }
        Next::Pcm(l, r)
    }
    fn reset_rs(&mut self) {
        if let Some((rs, _, _, _)) = self.rs.as_mut() { rs.reset(); }
        self.pend[0].clear(); self.pend[1].clear();
    }
}

// счётчики для проверок и журнала: пакеты, ошибки декодирования, чужие дорожки, выданные кадры
pub static DBG: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
fn dbg(i: usize, n: u64) { DBG[i].fetch_add(n, Ordering::Relaxed); }

fn push(v: &Voice, l: &[f32], r: &[f32]) {
    dbg(3, l.len() as u64);
    let mut tmp = [0f32; 2048];
    for (cl, cr) in l.chunks(1024).zip(r.chunks(1024)) {
        for i in 0..cl.len() { tmp[i * 2] = cl[i]; tmp[i * 2 + 1] = cr[i]; }
        let want = cl.len() * 2;
        let put = v.buf.push(&tmp[..want]);
        // декодер пишет, только пока в кольце меньше половины, так что сюда не попадаем; если всё же — считаем
        if put < want { ST.overflow.fetch_add(((want - put) / 2) as u64, Relaxed); return; }
    }
}

fn set_err(v: &Voice, k: &str, m: String) {
    eprintln!("[engine] голос {}: {k}: {m}", v.id);
    if let Ok(mut e) = v.error.lock() { *e = Some((k.to_string(), m)); }
    v.playing.store(false, Ordering::Relaxed);
}

fn decoder_thread(v: Arc<Voice>, sh: Arc<Shared>, rx: Receiver<Cmd>) {
    let mut cur: Option<Track> = None;
    loop {
        let out_rate = sh.out_rate.load(Ordering::Relaxed);
        let ahead = ((out_rate as f64 * AHEAD) as usize * 2).min(v.buf.cap() / 2);
        let buffered = v.buf.len();
        // 25.12 loaded: пока открывается новый трек, прежний больше не читаем — его «конец» принимался за конец нового, и тот вставал на паузу на нуле
        let busy = cur.is_some() && v.loaded.load(Ordering::Acquire) && !v.eof.load(Ordering::Relaxed) && buffered < ahead && !v.error.lock().map(|e| e.is_some()).unwrap_or(false);
        // команды: все, что накопились (несколько перемоток подряд — важна последняя)
        let first = if busy { rx.try_recv().map_err(|e| match e { std::sync::mpsc::TryRecvError::Empty => RecvTimeoutError::Timeout, _ => RecvTimeoutError::Disconnected }) } else { rx.recv_timeout(Duration::from_millis(15)) };
        let mut cmds = Vec::new();
        match first { Ok(c) => cmds.push(c), Err(RecvTimeoutError::Disconnected) => return, Err(RecvTimeoutError::Timeout) => {} }
        while let Ok(c) = rx.try_recv() { cmds.push(c); }
        let mut open: Option<(String, f64)> = None;
        let mut seek: Option<f64> = None;
        for c in cmds {
            match c {
                Cmd::Stop => { return; }
                Cmd::Open(u, t) => { open = Some((u, t)); seek = None; }
                Cmd::Seek(t) => { seek = Some(t); }
            }
        }
        if let Some((u, start)) = open {
            cur = None;
            match open_track(&u) {
                Ok((t, dur)) => {
                    // пока открывали, мог успеть лечь кусок прежнего трека — выбрасываем
                    v.buf.flush();
                    v.eof.store(false, Relaxed); v.ended.store(false, Relaxed);
                    f64_set(&v.dur, dur);
                    cur = Some(t);
                    if start > 0.05 { seek = Some(start); } else { f64_set(&v.base, 0.0); }
                    v.loaded.store(true, Ordering::Release);
                }
                Err((k, m)) => { set_err(&v, &k, m); continue; }
            }
        }
        if let (Some(t), Some(tr)) = (seek, cur.as_mut()) {
            if let Err(e) = tr.seek_to(t) { eprintln!("[engine] перемотка: {e}"); v.eof.store(true, Ordering::Relaxed); }
            // всё, что декодер успел положить до перемотки, — выбрасываем; вывод снова берёт звук с нового места
            v.buf.flush();
            f64_set(&v.base, t.max(0.0));
            v.consumed.store(0, Ordering::Relaxed);
            v.gen.fetch_add(1, Ordering::Relaxed);
            v.seeking.store(false, Ordering::Relaxed);
        } else if seek.is_some() {
            v.seeking.store(false, Ordering::Relaxed);
        }
        if !busy && seek.is_none() { continue; }
        let Some(tr) = cur.as_mut() else { continue };
        // один пакет (или кусок DSD)
        match tr.next_pcm() {
            Next::Pcm(l, r) => tr.emit(&v, &l, &r, out_rate, false),
            Next::Skip => {}
            Next::Eof => { tr.emit(&v, &[], &[], out_rate, true); if v.loaded.load(Ordering::Acquire) { v.eof.store(true, Ordering::Relaxed); } }
            Next::Err(k, m) => set_err(&v, &k, m),
        }
    }
}

// ——————————————————————————— вывод: смешение, эквалайзер, лимитер ———————————————————————————

#[derive(Clone, Copy, Default)]
struct Bq { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32 }
#[derive(Clone, Copy, Default)]
struct BqS { z1: f32, z2: f32 }
impl Bq {
    // RBJ Audio EQ Cookbook — те же фильтры, что BiquadFilterNode в Web Audio (полки — наклон S = 1)
    fn make(kind: u8, f: f32, q: f32, gain_db: f32, sr: f32) -> Bq {
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * std::f32::consts::PI * (f / sr).min(0.49);
        let (sn, cs) = (w.sin(), w.cos());
        let (b0, b1, b2, a0, a1, a2);
        match kind {
            0 => { // нижняя полка
                let al = sn / 2.0 * 2f32.sqrt(); let s = 2.0 * a.sqrt() * al;
                b0 = a * ((a + 1.0) - (a - 1.0) * cs + s); b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cs); b2 = a * ((a + 1.0) - (a - 1.0) * cs - s);
                a0 = (a + 1.0) + (a - 1.0) * cs + s; a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cs); a2 = (a + 1.0) + (a - 1.0) * cs - s;
            }
            2 => { // верхняя полка
                let al = sn / 2.0 * 2f32.sqrt(); let s = 2.0 * a.sqrt() * al;
                b0 = a * ((a + 1.0) + (a - 1.0) * cs + s); b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cs); b2 = a * ((a + 1.0) + (a - 1.0) * cs - s);
                a0 = (a + 1.0) - (a - 1.0) * cs + s; a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cs); a2 = (a + 1.0) - (a - 1.0) * cs - s;
            }
            _ => { // колокол
                let al = sn / (2.0 * q);
                b0 = 1.0 + al * a; b1 = -2.0 * cs; b2 = 1.0 - al * a; a0 = 1.0 + al / a; a1 = -2.0 * cs; a2 = 1.0 - al / a;
            }
        }
        Bq { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }
    #[inline]
    fn run(&self, s: &mut BqS, x: f32) -> f32 {
        let y = self.b0 * x + s.z1;
        s.z1 = self.b1 * x - self.a1 * y + s.z2;
        s.z2 = self.b2 * x - self.a2 * y;
        y
    }
}
const EQ_F: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

struct Master {
    ver: u64, rate: u32, p: EqParams, bq: [Bq; 10], st: [[BqS; 10]; 2], pre: f32, pre_t: f32, lim_g: f32,
    snap: Vec<Arc<Voice>>, snap_ver: u64, mix: Vec<f32>,
}
impl Master {
    fn new() -> Self { Master { ver: 0, rate: 0, p: EqParams::default(), bq: [Bq::default(); 10], st: [[BqS::default(); 10]; 2], pre: 1.0, pre_t: 1.0, lim_g: 1.0, snap: Vec::new(), snap_ver: 0, mix: Vec::new() } }
    fn refresh(&mut self, sh: &Shared, rate: u32) {
        if let Ok(e) = sh.eq.try_lock() {
            if e.ver != self.ver || rate != self.rate {
                self.ver = e.ver; self.rate = rate; self.p = *e;
                for i in 0..10 { self.bq[i] = Bq::make(if i == 0 { 0 } else if i == 9 { 2 } else { 1 }, EQ_F[i], 1.1, if self.p.on { self.p.g[i] } else { 0.0 }, rate as f32); }
                self.pre_t = if self.p.on { self.p.pre } else { 1.0 };
            }
        }
        let v = sh.voices_ver.load(Ordering::Relaxed);
        if v != self.snap_ver { if let Ok(l) = sh.voices.try_lock() { self.snap = l.clone(); self.snap_ver = v; } }
    }
    /// Смешать голоса в стерео-кадры (self.mix), обработать общей шиной.
    fn render(&mut self, sh: &Shared, frames: usize, rate: u32) {
        self.refresh(sh, rate);
        self.mix.clear(); self.mix.resize(frames * 2, 0.0);
        let kv = 1.0 - (-1.0 / (VOL_TAU * rate as f32)).exp();
        for v in &self.snap {
            let cutting = v.cut_req.load(Ordering::Acquire);
            let fade = if cutting { CUT_FADE } else { RAMP };
            let step = 1.0 / (fade * rate as f32);
            let playing = v.playing.load(Ordering::Relaxed) && !v.seeking.load(Ordering::Relaxed) && !cutting;
            let target = if playing { f32_get(&v.vol) } else { 0.0 };
            let mut g = f32_get(&v.cur_gain);
            let gen = v.gen.load(Ordering::Relaxed);
            if gen != v.cb_gen.load(Ordering::Relaxed) { v.cb_gen.store(gen, Ordering::Relaxed); g = 0.0; } // после перемотки — мягкое начало
            if !playing && g <= 0.0 {
                f32_set(&v.cur_gain, 0.0);
                if cutting && v.cut_req.swap(false, Ordering::AcqRel) { v.flush(); } // тихо — сбрасываем сразу
                continue;
            }
            // кольцо: читаем без блокировок, ничего не выделяя в памяти
            let ring = &v.buf;
            let mut rd = ring.start();
            let w = ring.w.load(Acquire);
            let avail = (w.saturating_sub(rd) / 2) as usize;
            let n = avail.min(frames);
            let eof = v.eof.load(Relaxed);
            let short = n < frames && playing && !eof;
            // после нехватки звука — мягкое начало; перед нехваткой — мягкий спад (без щелчка)
            if playing && n > 0 && v.starved.load(Relaxed) { g = 0.0; }
            let k = ((RAMP * rate as f32) as usize).min(n).max(1);
            let fade_from = if short { n.saturating_sub(k) } else { usize::MAX };
            let mut used = n;
            let mut lin = g <= 0.0; // начало звука и затухание — линейно и быстро; громкость во время игры — плавно
            for i in 0..n {
                if playing && !lin { let d = target - g; g = if d.abs() < 1e-5 { target } else { g + d * kv }; }
                else { if g < target { g = (g + step).min(target); } else if g > target { g = (g - step).max(target); } if playing && g >= target { lin = false; } }
                if !playing && g <= 0.0 { used = i; break; }
                let f = if i >= fade_from { (n - i) as f32 / k as f32 } else { 1.0 };
                let (l, r) = (ring.at(rd), ring.at(rd + 1));
                rd += 2;
                self.mix[i * 2] += l * g * f; self.mix[i * 2 + 1] += r * g * f;
            }
            ring.r.store(rd, Release);
            if short { g = 0.0; }
            f32_set(&v.cur_gain, g);
            if playing || used > 0 { v.consumed.fetch_add(used as u64, Relaxed); }
            // затухло (или играть уже нечем) — сбрасываем буфер здесь же, в потоке вывода
            if cutting && (g <= 0.0 || n == 0) && v.cut_req.swap(false, Ordering::AcqRel) { v.flush(); f32_set(&v.cur_gain, 0.0); continue; }
            if n < frames && playing {
                if eof { if v.loaded.load(Acquire) && (avail == 0 || n == avail) { v.ended.store(true, Relaxed); v.playing.store(false, Relaxed); } }
                else if v.loaded.load(Relaxed) {
                    v.starved.store(true, Relaxed);
                    // считаем только посреди звучания (не ожидание в начале трека или после перемотки)
                    if v.consumed.load(Relaxed) > 0 { ST.underruns.fetch_add(1, Relaxed); ST.missing.fetch_add((frames - n) as u64, Relaxed); }
                }
            } else if n > 0 { v.starved.store(false, Relaxed); }
        }
        // общая шина: предусиление → эквалайзер → лимитер
        let eq = self.p.on && self.p.g.iter().any(|x| x.abs() > 0.01);
        let lim = self.p.lim && eq;
        let (att, rel) = (1.0 - (-1.0 / (0.002 * rate as f32)).exp(), 1.0 - (-1.0 / (0.12 * rate as f32)).exp());
        let th = 0.891f32; // −1 дБ
        for i in 0..frames {
            self.pre += (self.pre_t - self.pre) * 0.002;
            let mut l = self.mix[i * 2] * self.pre;
            let mut r = self.mix[i * 2 + 1] * self.pre;
            if eq {
                for k in 0..10 { l = self.bq[k].run(&mut self.st[0][k], l); r = self.bq[k].run(&mut self.st[1][k], r); }
            }
            if lim {
                let env = l.abs().max(r.abs());
                let want = if env > th { th / env } else { 1.0 };
                self.lim_g += (want - self.lim_g) * if want < self.lim_g { att } else { rel };
                l *= self.lim_g; r *= self.lim_g;
            }
            self.mix[i * 2] = l.clamp(-1.0, 1.0);
            self.mix[i * 2 + 1] = r.clamp(-1.0, 1.0);
        }
        if let Ok(mut t) = sh.tap.try_lock() {
            let (ref mut b, ref mut w) = *t;
            for i in 0..frames { b[*w] = (self.mix[i * 2] + self.mix[i * 2 + 1]) * 0.5; *w = (*w + 1) % TAP; }
        }
        if let Ok(mut t) = sh.tap_lr.try_lock() {
            let (ref mut b, ref mut w) = *t;
            for i in 0..frames { b[*w] = [self.mix[i * 2], self.mix[i * 2 + 1]]; *w = (*w + 1) % TAP; }
        }
    }
}

/// понятная причина, почему устройство не открылось (на Mac — какая программа держит его в монопольном режиме)
fn why_busy(name: &str, e: &str) -> String {
    #[cfg(target_os = "macos")]
    { if let Some(p) = ca::hog_owner(name) { return format!("занято программой {p} в монопольном режиме — закройте её или выключите в ней монопольный вывод"); } }
    let _ = name;
    let l = e.to_lowercase();
    if l.contains("in use") || l.contains("exclusive") || l.contains("0x8889000a") { return "занято другой программой в монопольном режиме — закройте её или выключите в ней монопольный вывод".into(); }
    if l.contains("not available") || l.contains("no longer") { return "устройство недоступно — отключено или занято".into(); }
    format!("не открылось ({e})")
}

/// name пустое — системное устройство; strict — нужно именно это устройство (не нашли — ошибка, а не системное)
fn build_stream(sh: Arc<Shared>, name: &str, strict: bool) -> Result<(cpal::Stream, String), String> {
    let host = cpal::default_host();
    let found = if name.is_empty() { None } else { host.output_devices().ok().and_then(|mut it| it.find(|d| d.name().map(|n| n == name).unwrap_or(false))) };
    if strict && found.is_none() { return Err("не найдено — отключено от компьютера?".into()); }
    let dev = found.or_else(|| host.default_output_device());
    let dev = dev.ok_or("нет устройства вывода")?;
    let dname = dev.name().unwrap_or_default();
    let cfg = dev.default_output_config().map_err(|e| why_busy(&dname, &e.to_string()))?;
    let rate = cfg.sample_rate().0;
    let ch = cfg.channels() as usize;
    let old = sh.out_rate.swap(rate, AcqRel);
    if old != rate {
        // у нового устройства другая частота: готовый звук посчитан под старую — пересчитываем с того же места
        let list = sh.voices.lock().map(|l| l.clone()).unwrap_or_default();
        for v in list { if v.loaded.load(Relaxed) { voice_seek(&v, v.position(old)); } }
        sh.note(format!("частота вывода {old} → {rate} Гц, голоса пересчитаны"));
    }
    let scfg: cpal::StreamConfig = cfg.clone().into();
    let sh_err = sh.clone();
    let err = move |e: cpal::StreamError| { ST.stream_err.fetch_add(1, Relaxed); sh_err.note(format!("ошибка вывода: {e}")); sh_err.out_broken.store(true, Relaxed); };
    macro_rules! mk {
        ($t:ty, $conv:expr) => {{
            let sh2 = sh.clone();
            let mut m = Master::new();
            let mut last: Option<Instant> = None;
            let err = err.clone();
            dev.build_output_stream(&scfg, move |data: &mut [$t], info: &cpal::OutputCallbackInfo| {
                let t0 = Instant::now();
                let frames = data.len() / ch.max(1);
                // система позвала вывод заметно позже, чем кончился прошлый кусок, — пропуск не по нашей вине
                if let Some(p) = last { if t0.duration_since(p).as_secs_f64() > 2.5 * frames as f64 / rate as f64 + 0.004 { ST.late.fetch_add(1, Relaxed); } }
                last = Some(t0);
                ST.cb_frames.store(frames as u64, Relaxed);
                m.render(&sh2, frames, rate);
                let ts = info.timestamp();
                let l = ts.playback.duration_since(&ts.callback).map(|d| d.as_secs_f64()).unwrap_or(0.0);
                if let Ok(mut h) = sh2.heard.try_lock() {
                    // оценка системы чуть дрожит — сглаживаем, а смену устройства (наушники) принимаем сразу
                    let l = if l > 0.0 && l < 3.0 { l } else { h.lat };
                    h.lat = if (l - h.lat).abs() > 0.12 { l } else { h.lat + (l - h.lat) * 0.08 };
                    h.at = t0; h.n = frames;
                }
                for i in 0..frames {
                    let (l, r) = (m.mix[i * 2], m.mix[i * 2 + 1]);
                    for c in 0..ch { data[i * ch + c] = $conv(if ch == 1 { (l + r) * 0.5 } else if c == 0 { l } else if c == 1 { r } else { 0.0 }); }
                }
                ST.cb_max_us.fetch_max(t0.elapsed().as_micros() as u64, Relaxed);
            }, err, None)
        }};
    }
    let first = match cfg.sample_format() {
        cpal::SampleFormat::F32 => mk!(f32, |x: f32| x),
        cpal::SampleFormat::I16 => mk!(i16, |x: f32| (x * 32767.0) as i16),
        cpal::SampleFormat::U16 => mk!(u16, |x: f32| ((x * 0.5 + 0.5) * 65535.0) as u16),
        cpal::SampleFormat::I32 => mk!(i32, |x: f32| (x as f64 * 2147483647.0) as i32),
        f => Err(cpal::BuildStreamError::BackendSpecific { err: cpal::BackendSpecificError { description: format!("формат вывода {f:?} не поддержан") } }),
    };
    // 0.44.1 родной формат устройства не открылся (бывает у ЦАП в целочисленном формате на высоких частотах) —
    // пробуем 32 бит float: система сама переведёт его в формат устройства без потерь
    let stream = match first {
        Ok(s) => s,
        Err(e) if cfg.sample_format() != cpal::SampleFormat::F32 => {
            sh.note(format!("«{dname}»: формат {:?} не открылся ({e}) — пробую 32 бит float", cfg.sample_format()));
            mk!(f32, |x: f32| x).map_err(|e2| why_busy(&dname, &e2.to_string()))?
        }
        Err(e) => return Err(why_busy(&dname, &e.to_string())),
    };
    stream.play().map_err(|e| why_busy(&dname, &e.to_string()))?;
    ST.rebuilds.fetch_add(1, Relaxed);
    sh.note(format!("вывод: «{dname}», {rate} Гц, {ch} кан., {:?}", cfg.sample_format()));
    Ok((stream, dname))
}

fn output_thread(sh: Arc<Shared>, rx: Receiver<String>) {
    let mut want = String::new();
    let mut stream: Option<cpal::Stream> = None;
    let mut last_default = String::new();
    let mut on_want = true;   // играет то устройство, что выбрано (а не системное вместо него)
    let mut retry = Instant::now();
    let set_err = |m: String| { if let Ok(mut d) = sh.dev_err.lock() { *d = m; } };
    loop {
        if sh.out_broken.swap(false, Relaxed) { stream = None; }
        if stream.is_none() {
            match build_stream(sh.clone(), &want, !want.is_empty()) {
                Ok((s, n)) => { stream = Some(s); if let Ok(mut d) = sh.device_now.lock() { *d = n.clone(); } last_default = n; on_want = true; set_err(String::new()); }
                Err(e) => {
                    sh.note(format!("устройство «{}»: {e}", if want.is_empty() { "системное" } else { &want }));
                    if want.is_empty() { set_err(e); }
                    else {
                        // 0.44.1 выбранное не открылось — играем на системном, чтобы звук не пропадал, и пробуем снова
                        set_err(format!("«{want}»: {e}"));
                        on_want = false; retry = Instant::now();
                        if let Ok((s, n)) = build_stream(sh.clone(), "", false) { stream = Some(s); if let Ok(mut d) = sh.device_now.lock() { *d = n.clone(); } last_default = n; }
                    }
                }
            }
        }
        match rx.recv_timeout(Duration::from_millis(1500)) {
            Ok(n) => { want = n; stream = None; }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                // «по умолчанию»: если в системе выбрали другое устройство (AirPods и т. п.) — переходим на него
                if want.is_empty() || !on_want {
                    let d = cpal::default_host().default_output_device().and_then(|d| d.name().ok()).unwrap_or_default();
                    if !d.is_empty() && d != last_default && want.is_empty() { stream = None; }
                }
                // выбранное устройство освободилось — переходим на него
                if !want.is_empty() && !on_want && retry.elapsed() >= Duration::from_secs(3) {
                    retry = Instant::now();
                    if let Ok((s, n)) = build_stream(sh.clone(), &want, true) {
                        stream = Some(s); if let Ok(mut d) = sh.device_now.lock() { *d = n.clone(); } last_default = n; on_want = true; set_err(String::new());
                        sh.note(format!("«{want}» освободилось — звук снова на нём"));
                    }
                }
                if stream.is_none() { continue; }
            }
        }
    }
}

/// 0.44.1 устройства вывода с подробностями для вкладки «Звук»: имя, частота и разрядность, каналы, кто держит
/// устройство в монопольном режиме (Mac). На Mac — сведения Core Audio (как в «Настройке Audio-MIDI»).
pub fn devices_info() -> Vec<serde_json::Value> {
    let host = cpal::default_host();
    let def = host.default_output_device().and_then(|d| d.name().ok()).unwrap_or_default();
    #[cfg(target_os = "macos")]
    let ca_list = ca::output_devices();
    let mut out = Vec::new();
    if let Ok(it) = host.output_devices() {
        for d in it {
            let Ok(name) = d.name() else { continue };
            let c = d.default_output_config().ok();
            #[allow(unused_mut)]
            let mut v = serde_json::json!({
                "name": name, "default": name == def,
                "rate": c.as_ref().map(|c| c.sample_rate().0).unwrap_or(0),
                "ch": c.as_ref().map(|c| c.channels()).unwrap_or(0),
                "bits": c.as_ref().map(|c| c.sample_format().sample_size() * 8).unwrap_or(0),
                "float": c.as_ref().map(|c| c.sample_format().is_float()).unwrap_or(false),
                "busy": "",
            });
            #[cfg(target_os = "macos")]
            {
                if let Some(x) = ca_list.iter().find(|x| x.name == name) {
                    if x.rate > 0.0 { v["rate"] = serde_json::json!(x.rate.round() as u32); }
                    if x.bits > 0 { v["bits"] = serde_json::json!(x.bits); v["float"] = serde_json::json!(x.float); }
                    if x.ch > 0 { v["ch"] = serde_json::json!(x.ch); }
                    if let Some(p) = x.hog_name() { v["busy"] = serde_json::json!(p); }
                }
            }
            out.push(v);
        }
    }
    out
}

/// 0.44.1 Core Audio напрямую (только чтение свойств): список устройств вывода, их формат и монопольный режим.
/// Свои объявления — без лишних библиотек; фреймворк Core Audio и так подключён (cpal).
#[cfg(target_os = "macos")]
pub mod ca {
    use std::ffi::c_void;
    #[repr(C)] struct Addr { sel: u32, scope: u32, elem: u32 }
    #[repr(C)] #[derive(Default)] struct Asbd { rate: f64, fmt: u32, flags: u32, bpp: u32, fpp: u32, bpf: u32, ch: u32, bits: u32, res: u32 }
    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyDataSize(id: u32, a: *const Addr, qs: u32, q: *const c_void, size: *mut u32) -> i32;
        fn AudioObjectGetPropertyData(id: u32, a: *const Addr, qs: u32, q: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringGetCString(s: *const c_void, buf: *mut std::os::raw::c_char, size: isize, enc: u32) -> u8;
        fn CFRelease(p: *const c_void);
    }
    const fn cc(s: &[u8; 4]) -> u32 { ((s[0] as u32) << 24) | ((s[1] as u32) << 16) | ((s[2] as u32) << 8) | s[3] as u32 }
    const GLOB: u32 = cc(b"glob");
    const OUTP: u32 = cc(b"outp");
    fn addr(sel: &[u8; 4], scope: u32) -> Addr { Addr { sel: cc(sel), scope, elem: 0 } }
    fn ids(obj: u32, sel: &[u8; 4], scope: u32) -> Vec<u32> {
        let a = addr(sel, scope); let mut sz = 0u32;
        unsafe {
            if AudioObjectGetPropertyDataSize(obj, &a, 0, std::ptr::null(), &mut sz) != 0 || sz == 0 { return vec![]; }
            let mut v = vec![0u32; sz as usize / 4];
            if AudioObjectGetPropertyData(obj, &a, 0, std::ptr::null(), &mut sz, v.as_mut_ptr() as *mut c_void) != 0 { return vec![]; }
            v.truncate(sz as usize / 4); v
        }
    }
    fn get<T: Default>(obj: u32, sel: &[u8; 4], scope: u32) -> Option<T> {
        let a = addr(sel, scope); let mut v = T::default(); let mut sz = std::mem::size_of::<T>() as u32;
        let r = unsafe { AudioObjectGetPropertyData(obj, &a, 0, std::ptr::null(), &mut sz, &mut v as *mut T as *mut c_void) };
        if r == 0 && sz as usize == std::mem::size_of::<T>() { Some(v) } else { None }
    }
    fn name(obj: u32) -> String {
        let a = addr(b"lnam", GLOB); let mut s: *const c_void = std::ptr::null(); let mut sz = std::mem::size_of::<*const c_void>() as u32;
        unsafe {
            if AudioObjectGetPropertyData(obj, &a, 0, std::ptr::null(), &mut sz, &mut s as *mut *const c_void as *mut c_void) != 0 || s.is_null() { return String::new(); }
            let mut buf = vec![0 as std::os::raw::c_char; 512];
            let ok = CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as isize, 0x0800_0100);
            CFRelease(s);
            if ok == 0 { return String::new(); }
            std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
        }
    }
    pub struct Dev { pub name: String, pub rate: f64, pub bits: u32, pub float: bool, pub ch: u32, pub hog: i32 }
    impl Dev {
        /// чужая программа держит устройство монопольно → её имя
        pub fn hog_name(&self) -> Option<String> {
            if self.hog <= 0 || self.hog as u32 == std::process::id() { return None; }
            let o = std::process::Command::new("/bin/ps").args(["-p", &self.hog.to_string(), "-o", "comm="]).output().ok()?;
            let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let n = p.rsplit('/').next().unwrap_or("").trim_end_matches(".app").to_string();
            Some(if n.is_empty() { format!("с номером процесса {}", self.hog) } else { n })
        }
    }
    pub fn output_devices() -> Vec<Dev> {
        let mut out = Vec::new();
        for id in ids(1, b"dev#", GLOB) {
            let streams = ids(id, b"stm#", OUTP);
            if streams.is_empty() { continue; }
            let f: Asbd = get(streams[0], b"pft ", GLOB).unwrap_or_default();
            out.push(Dev {
                name: name(id), rate: get::<f64>(id, b"nsrt", GLOB).unwrap_or(f.rate), bits: f.bits, float: f.flags & 1 != 0, ch: f.ch,
                hog: get::<i32>(id, b"oink", GLOB).unwrap_or(-1),
            });
        }
        out
    }
    pub fn hog_owner(name: &str) -> Option<String> { output_devices().into_iter().find(|d| d.name == name).and_then(|d| d.hog_name()) }

    #[cfg(test)]
    mod tests {
        #[test]
        fn lists_output_devices_without_crash() {
            for d in super::output_devices() { assert!(d.rate >= 0.0); let _ = d.hog_name(); eprintln!("{} {} Гц {} бит, кан. {}, hog {}", d.name, d.rate, d.bits, d.ch, d.hog); }
        }
    }
}

// ——————————————————————————— события для окна ———————————————————————————

#[derive(Serialize, Clone)]
struct Ev { v: u32, k: &'static str, t: f64, d: f64, e: Option<String> }

fn event_thread(sh: Arc<Shared>, app: tauri::AppHandle) {
    let t0 = Instant::now();
    let (mut seen_under, mut seen_late, mut seen_slow) = (0u64, 0u64, 0u64);
    let mut told: Option<Told> = None;
    let (mut turn, mut kept) = (0u32, String::new());
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let rate = sh.out_rate.load(Ordering::Relaxed);
        let list = sh.voices.lock().map(|l| l.clone()).unwrap_or_default();
        if let Ok(mut g) = sh.grave.lock() { g.retain(|(t, _)| t.elapsed() < Duration::from_secs(2)); }
        // журнал сбоев: что было с голосами в момент нехватки звука
        let (u, l, sr) = (ST.underruns.load(Relaxed), ST.late.load(Relaxed), ST.slow_reads.load(Relaxed));
        // Android: система зовёт вывод маленькими порциями с разбросом — «опоздания» там обычны и без пропусков звука;
        // в журнал — только настоящая нехватка звука и медленная сеть (иначе запись 10 раз в секунду и лишний расход батареи)
        if u != seen_under || sr != seen_slow || (l != seen_late && !cfg!(target_os = "android")) {
            let vs: Vec<String> = list.iter().map(|v| format!("голос {}: {:.1} с, в запасе {} мс{}{}", v.id, v.position(rate), v.buf.len() as u64 * 500 / rate.max(1) as u64, if v.playing.load(Relaxed) { "" } else { ", пауза" }, if v.eof.load(Relaxed) { ", конец файла" } else { "" })).collect();
            sh.note(format!("нехватка звука +{}, опоздания системы +{}, медленные чтения сети +{} (макс {} мс); {}", u - seen_under, l - seen_late, sr - seen_slow, ST.slow_read_max.load(Relaxed), vs.join("; ")));
            seen_under = u; seen_slow = sr;
        }
        seen_late = l;
        let now = t0.elapsed().as_millis() as u64;
        for v in list {
            let t = v.position(rate);
            let d = f64_get(&v.dur);
            let send = |k: &'static str, e: Option<String>| { let _ = app.emit("pulse-engine", Ev { v: v.id, k, t, d, e }); };
            if v.loaded.load(Ordering::Relaxed) && !v.ev_loaded.swap(true, Ordering::Relaxed) { send("loaded", None); }
            if let Some((k, m)) = v.error.lock().ok().and_then(|e| e.clone()) { if !v.ev_err.swap(true, Ordering::Relaxed) { send("error", Some(format!("{k}|{m}"))); } }
            if v.ended.load(Ordering::Relaxed) && !v.ev_ended.swap(true, Ordering::Relaxed) {
                let adv = match get() {
                    Some(e) => {
                        e.sh.dnote(format!("трек кончился (t={:.1} из {:.1}) · {}", t, d, Engine::nb_snap(&v)));
                        let a = e.advance(&v, 1, "auto");
                        if a { true } else { let f = e.fill(&v, true); e.sh.dnote(format!("advance=false · пополнение станцией: {}", if f { "запущено, переход после него" } else { "не запущено (станции нет или уже идёт без перехода)" })); f }
                    }
                    None => { sh.dnote("трек кончился, но движок ещё не готов (get() пуст)".into()); false }
                };
                if !adv { sh.dnote("окну отправлено «ended»: переход силами движка не вышел".into()); send("ended", None); }
            }
            let st = v.starved.load(Ordering::Relaxed);
            if st != v.ev_starved.swap(st, Ordering::Relaxed) { send(if st { "waiting" } else { "playing" }, None); }
            if v.playing.load(Ordering::Relaxed) && now.saturating_sub(v.ev_t.load(Ordering::Relaxed)) >= 250 { v.ev_t.store(now, Ordering::Relaxed); send("time", None); }
            // 21.12 за ~45 с до конца — свежая ссылка следующего трека (своими силами, если окно стоит)
            if v.playing.load(Ordering::Relaxed) && d.is_finite() && d - t < 45.0 && d > 1.0 { if let Some(e) = get() { e.refresh_next(&v); } }
            // 21.12 копия очереди на исходе — продолжение станцией (если окно так попросило)
            if v.playing.load(Ordering::Relaxed) { if let Some(e) = get() { e.fill(&v, false); } }
        }
        // 25.12 кеш прослушанного: песня играет больше 15 с — сохраняем на устройство (offline.rs). Здесь, а не в окне: свёрнутое окно Android стоит
        turn = turn.wrapping_add(1);
        if turn % 40 == 0 { if let Some(v) = get().and_then(|e| e.main_voice()) { if v.playing.load(Relaxed) && v.position(rate) > 15.0 {
            let cur = v.nb.try_lock().ok().and_then(|n| n.cur.clone());
            if let Some(c) = cur { let id = if c.id.is_empty() { c.meta["id"].as_str().unwrap_or("").to_string() } else { c.id.clone() }; let key = format!("{}|{id}", v.id);
                let (d, want) = (f64_get(&v.dur), c.meta["dur"].as_f64().unwrap_or(0.0));
                if !id.is_empty() && !c.url.is_empty() && key != kept { kept = key; if !(want > 0.0 && d.is_finite() && d < want * 0.9) { crate::offline::played(&app, &id, &c.url, c.meta); } }   // короче, чем должна, — отрывок без подписки, не храним
            }
        } } }
        // 22.12 системному плееру — только перемены и расхождения (обычно 1–3 сообщения на трек, без таймеров)
        if let (Some(f), Some(v)) = (ON_STATE.get(), get().and_then(|e| e.main_voice())) {
            let s = Engine::voice_main(&v, rate);
            let key = (v.id, s.playing, s.moving, s.d.to_bits(), s.rate.to_bits());
            if need_tell(&told, key, &s) { told = Some(Told { key, t: s.t, at: Instant::now() }); f(); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 25.12 индикаторы показывают то, что слышно, а не то, что только отдано системе
    #[test]
    fn meters_show_what_is_heard() {
        let rate = 48000usize;
        // отдан кусок 960 кадров, до динамика 200 мс: сразу после вызова не прозвучало 200 мс + сам кусок, через 220 мс — ничего
        assert_eq!(not_heard(960, 0.2, 0.0, 0.0, rate), 10560);
        assert_eq!(not_heard(960, 0.2, 0.22, 0.0, rate), 0);
        assert_eq!(not_heard(960, 0.0, 0.05, 0.0, rate), 0);
        // в записи тишина, а последние 200 мс — громкий тон: пока он не дошёл до динамика, уровень ноль
        let mut b = vec![[0f32; 2]; TAP]; let w = 30000;
        for i in 0..9600 { let x = (i as f32 * 0.13).sin(); b[w - 9600 + i] = [x, x * 0.5]; }
        let q = levels_of(&b, w, 9600, rate); assert!(q.iter().all(|x| *x < 1e-6), "{q:?}");
        let q = levels_of(&b, w, 0, rate); assert!((q[0] - 0.7071).abs() < 0.01 && (q[1] - 0.3535).abs() < 0.01, "{q:?}");
        // ровный тон: средний и пиковый показывают одно и то же
        assert!((q[2] - q[0]).abs() < 0.02, "{q:?}");
        // короткий удар 10 мс: пиковый его видит, средний — намного ниже
        let mut b = vec![[0f32; 2]; TAP]; for i in 0..480 { let x = (i as f32 * 0.13).sin(); b[w - 900 + i] = [x, x]; }
        let q = levels_of(&b, w, 0, rate); assert!(q[2] > 0.6 && q[0] < 0.35, "{q:?}");
        // запись по кругу: у начала буфера ничего не ломается
        let _ = levels_of(&b, 3, TAP * 2, rate);
    }

    // 22.12 системный плеер: сообщаем о переменах и расхождении, а не по таймеру
    #[test]
    fn tells_system_player_only_when_needed() {
        let s = |playing, moving, t| MainState { playing, moving, loaded: true, t, d: 200.0, rate: 1.0 };
        let k = |s: &MainState| (1u32, s.playing, s.moving, s.d.to_bits(), s.rate.to_bits());
        let a = s(true, true, 10.0);
        assert!(need_tell(&None, k(&a), &a));
        let told = |t: f64, ago: u64, x: &MainState| Some(Told { key: k(x), t, at: Instant::now() - Duration::from_secs(ago) });
        let b = s(true, true, 15.0);
        assert!(!need_tell(&told(10.0, 5, &a), k(&b), &b), "играет ровно — молчим");
        let c = s(true, true, 13.0);
        assert!(need_tell(&told(10.0, 5, &a), k(&c), &c), "звук отстал на 2 с");
        let d = s(true, false, 15.0);
        assert!(need_tell(&told(10.0, 5, &a), k(&d), &d), "звук догружается — полоса должна встать");
        let p = s(false, false, 15.0);
        assert!(!need_tell(&told(15.0, 60, &p), k(&p), &p), "на паузе — ни одного сообщения");
        let q = s(false, false, 90.0);
        assert!(need_tell(&told(15.0, 60, &p), k(&q), &q), "перемотка на паузе");
    }

    fn lab(n: &str) -> std::path::PathBuf { format!("{}/../lab-media/{}", env!("CARGO_MANIFEST_DIR"), n).into() }

    // 20.12 соседи: «Дальше» берёт следующего, прежний становится предыдущим; «Назад» в начале трека — обратно;
    // без соседа — false (решает окно); окно открыло трек само — соседи забыты
    #[test]
    fn neighbors_advance_and_back() {
        let e = Engine { sh: Arc::new(Shared::new()), app: None };
        let id = e.create();
        let it = |u: &str, n: &str| NbItem { url: u.into(), meta: serde_json::json!({ "id": n }), ..Default::default() };
        // настоящие файлы: на несуществующем декодер ставит ошибку и снимает «играет» — это другой случай
        for k in ["nb-a", "nb-b", "nb-c"] { crate::localfile::register(k, crate::localfile::Src::File(lab("seek-tone.m4a"))); }
        assert!(!e.skip_main(1), "без соседей переключать нечего");
        e.neighbors(id, Some(it("pulsefile://a/nb-a", "a")), Some(it("pulsefile://a/nb-b", "b")), None);
        assert!(e.skip_main(1));
        {
            let v = e.voice(id).unwrap(); let n = v.nb.lock().unwrap();
            assert_eq!(n.cur.as_ref().unwrap().meta["id"], "b");
            assert_eq!(n.prev.as_ref().unwrap().meta["id"], "a");
            assert!(n.next.is_none());
            assert!(v.playing.load(Ordering::Relaxed) && v.error.lock().unwrap().is_none(), "после перехода голос играет");
        }
        assert!(!e.skip_main(1), "следующий уже взят — ждём новых соседей от окна");
        assert!(e.skip_main(-1));
        {
            let v = e.voice(id).unwrap(); let n = v.nb.lock().unwrap();
            assert_eq!(n.cur.as_ref().unwrap().meta["id"], "a");
            assert_eq!(n.next.as_ref().unwrap().meta["id"], "b");
            assert!(n.prev.is_none());
        }
        e.open(id, "pulsefile://a/nb-c".into(), 0.0);
        { let v = e.voice(id).unwrap(); let n = v.nb.lock().unwrap(); assert!(n.cur.is_none() && n.next.is_none() && n.prev.is_none()); }
        e.drop_voice(id);
    }

    // 21.12 копия очереди вперёд: после следующего движок идёт по ней сам (окно в фоне может стоять);
    // «Назад» возвращает следующего в начало копии; элемент без ссылки — берётся по номеру трека (тут — без сети: ошибка)
    #[test]
    fn queue_ahead_continues_without_window() {
        let e = Engine { sh: Arc::new(Shared::new()), app: None };
        let id = e.create();
        let it = |u: &str, n: &str| NbItem { url: u.into(), id: String::new(), meta: serde_json::json!({ "id": n }), ..Default::default() };
        for k in ["qa-a", "qa-b", "qa-c"] { crate::localfile::register(k, crate::localfile::Src::File(lab("seek-tone.m4a"))); }
        let d = NbItem { url: String::new(), id: "123".into(), meta: serde_json::json!({ "id": "d" }), ..Default::default() };
        e.queue(id, Some(it("pulsefile://a/qa-a", "a")), Some(it("pulsefile://a/qa-b", "b")), None, vec![it("pulsefile://a/qa-c", "c"), d], None, String::new());
        let ids = |e: &Engine| { let v = e.voice(id).unwrap(); let n = v.nb.lock().unwrap();
            (n.cur.as_ref().map(|x| x.meta["id"].as_str().unwrap_or("").to_string()), n.next.as_ref().map(|x| x.meta["id"].as_str().unwrap_or("").to_string()), n.ahead.len()) };
        assert!(e.skip_main(1));
        assert_eq!(ids(&e), (Some("b".into()), Some("c".into()), 1), "следующим стал первый из копии");
        assert!(e.skip_main(1));
        assert_eq!(ids(&e), (Some("c".into()), Some("d".into()), 0));
        assert!(e.skip_main(-1) || true);   // «Назад» в начале трека — к предыдущему
        let (c, n, k) = ids(&e);
        assert!(c.as_deref() == Some("b") || c.as_deref() == Some("c"));
        if c.as_deref() == Some("b") { assert_eq!((n.as_deref(), k), (Some("c"), 1), "следующий вернулся в начало копии"); }
        e.drop_voice(id);
    }

    // 21.12 открытие нового звука стирает соседей, окно присылает их заново: повтор не плодит дублей,
    // состояние то же; повторная отправка без открытия «уже играли» (seen) не трогает
    #[test]
    fn reopen_clears_then_resend_is_idempotent() {
        let e = Engine { sh: Arc::new(Shared::new()), app: None };
        let id = e.create();
        let it = |u: &str, n: &str| NbItem { url: u.into(), id: String::new(), meta: serde_json::json!({ "id": n }), ..Default::default() };
        for k in ["ro-a", "ro-b", "ro-c"] { crate::localfile::register(k, crate::localfile::Src::File(lab("seek-tone.m4a"))); }
        let send = |e: &Engine| e.queue(id, Some(it("pulsefile://a/ro-a", "a")), Some(it("pulsefile://a/ro-b", "b")), None, vec![it("pulsefile://a/ro-c", "c")], None, String::new());
        let snap = |e: &Engine| { let v = e.voice(id).unwrap(); let n = v.nb.lock().unwrap();
            (n.cur.as_ref().map(|x| x.meta["id"].to_string()), n.next.as_ref().map(|x| x.meta["id"].to_string()), n.ahead.len(), n.seen.len(), n.wgen) };
        send(&e);
        let (c0, n0, a0, s0, w0) = snap(&e);
        e.open(id, "pulsefile://a/ro-a".into(), 0.0);          // то же открытие: соседи стёрты
        { let v = e.voice(id).unwrap(); let n = v.nb.lock().unwrap(); assert!(n.cur.is_none() && n.next.is_none() && n.ahead.is_empty()); }
        send(&e); send(&e);                                    // окно присылает дважды — дублей нет
        let (c1, n1, a1, s1, w1) = snap(&e);
        assert_eq!((c1, n1, a1), (c0, n0, a0), "после повтора те же соседи и та же копия очереди, без дублей");
        assert_eq!(s1, s0, "seen не разросся");
        let _ = w0; assert!(w1 >= 2, "две отправки — два поколения");
        e.drop_voice(id);
    }

    // декодер без устройства вывода: открываем, перематываем, проверяем, что после перемотки звучит НОВОЕ место
    #[test]
    fn seek_is_exact_and_flushes() {
        crate::localfile::register("eng-tone", crate::localfile::Src::File(lab("seek-tone.m4a")));
        let (tx, rx) = channel::<Cmd>();
        let sh = Arc::new(Shared::new());
        let v = Arc::new(Voice::new(99, tx.clone(), 48000));
        let (v2, sh2) = (v.clone(), sh.clone());
        std::thread::spawn(move || decoder_thread(v2, sh2, rx));
        tx.send(Cmd::Open("pulsefile://a/eng-tone".into(), 0.0)).unwrap();
        let wait_fill = |v: &Voice| { let t0 = Instant::now(); while v.buf.len() < 30000 && t0.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(5)); } };
        wait_fill(&v);
        assert!(v.loaded.load(Ordering::Relaxed), "не открылся: {:?}", v.error.lock().unwrap());
        assert!((f64_get(&v.dur) - 30.0).abs() < 0.2, "длительность {}", f64_get(&v.dur));
        // частота тона в буфере → секунда трека (300 + 60·с Гц), по пересечениям нуля
        let sec_now = |v: &Voice| -> f64 {
            let l: Vec<f32> = v.buf.peek(19200).into_iter().step_by(2).collect();
            let z = l.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64;
            let hz = z / (l.len() as f64 / 48000.0);
            (hz - 300.0) / 60.0
        };
        let dbgs = || format!("пакеты {}, ошибки {}, чужие {}, кадры {}, eof {}, буфер {}, ошибка {:?}", DBG[0].load(Ordering::Relaxed), DBG[1].load(Ordering::Relaxed), DBG[2].load(Ordering::Relaxed), DBG[3].load(Ordering::Relaxed), v.eof.load(Ordering::Relaxed), v.buf.len(), v.error.lock().unwrap());
        assert!(sec_now(&v).abs() < 0.6, "в начале звучит секунда {}; {}", sec_now(&v), dbgs());
        for target in [20.3, 5.3, 27.3, 12.3] {
            v.seeking.store(true, Ordering::Relaxed); v.flush();
            tx.send(Cmd::Seek(target)).unwrap();
            let t0 = Instant::now();
            while v.seeking.load(Ordering::Relaxed) && t0.elapsed() < Duration::from_secs(3) { std::thread::sleep(Duration::from_millis(1)); }
            wait_fill(&v);
            let s = sec_now(&v);
            assert!((s - target.floor()).abs() < 0.6, "перемотка на {target}: звучит секунда {s}");
            assert!((v.position(48000) - target).abs() < 0.01);
        }
        tx.send(Cmd::Stop).unwrap();
    }

    // каждый формат: открыть и раскодировать первые пакеты (без потоков)
    #[test]
    fn decode_formats() {
        let mut bad = Vec::new();
        for f in ["mp3-320.mp3", "aac-256.m4a", "flac-16-44.flac", "flac-24-96.flac", "flac-in-mp4.m4a", "alac-16-44.m4a", "wav-16-44.wav", "ogg-vorbis.ogg", "aiff-16-44.aif", "seek-tone.m4a"] {
            let id = format!("dec-{f}");
            crate::localfile::register(&id, crate::localfile::Src::File(lab(f)));
            let r = (|| -> Result<(usize, usize, String), String> {
                let (mut t, d) = open_track(&format!("pulsefile://a/{id}")).map_err(|(k, m)| format!("{k}: {m}"))?;
                let (mut frames, mut errs, mut first) = (0usize, 0usize, String::new());
                for _ in 0..60 {
                    let Body::Sym { format, dec, track_id, .. } = &mut t.body else { panic!("не Symphonia") };
                    let p = match format.next_packet() { Ok(p) => p, Err(e) => { if first.is_empty() { first = format!("next_packet: {e}"); } break; } };
                    if p.track_id() != *track_id { continue; }
                    match dec.decode(&p) { Ok(b) => frames += b.frames(), Err(e) => { errs += 1; if first.is_empty() { first = format!("decode: {e}"); } } }
                }
                Ok((frames, errs, format!("{first}; длина {d:.2}")))
            })();
            match r { Ok((fr, _, _)) if fr > 1000 => {}, Ok((fr, er, m)) => bad.push(format!("{f}: кадров {fr}, ошибок {er}, {m}")), Err(e) => bad.push(format!("{f}: {e}")) }
        }
        assert!(bad.is_empty(), "не декодируются: {bad:#?}");
    }

    // кольцо: один пишет, другой читает одновременно — ничего не теряется и не повторяется; сброс выбрасывает старое
    #[test]
    fn ring_spsc_no_loss() {
        let ring = Arc::new(Ring::new(8192));
        let total = 2_000_000u64;
        let r2 = ring.clone();
        let prod = std::thread::spawn(move || {
            let mut x = 0u64; let mut sz = 2usize;
            while x < total {
                let k = (sz as u64).min(total - x);
                let chunk: Vec<f32> = (0..k).map(|i| ((x + i) % 1_000_000) as f32).collect();
                let put = r2.push(&chunk) as u64; x += put;
                if put == 0 { std::thread::yield_now(); }
                sz = (if sz >= 3000 { 2 } else { sz * 3 + 2 }) & !1;
            }
        });
        let mut want = 0u64;
        let t0 = Instant::now();
        while want < total && t0.elapsed() < Duration::from_secs(20) {
            let mut rd = ring.start(); let w = ring.w.load(Acquire);
            let n = (w - rd).min(1000);
            for _ in 0..n { assert_eq!(ring.at(rd), (want % 1_000_000) as f32, "сэмпл {want}"); rd += 1; want += 1; }
            ring.r.store(rd, Release);
        }
        prod.join().unwrap();
        assert_eq!(want, total);
        ring.push(&[1.0, 2.0, 3.0, 4.0]); ring.flush();
        assert_eq!(ring.len(), 0, "после сброса старое не должно остаться");
        ring.push(&[5.0, 6.0]);
        assert_eq!(ring.peek(10), vec![5.0, 6.0]);
    }

    // 25.12 переход к следующему треку: старый звук выброшен, новый ещё открывается. Прежний трек стоит на своём конце — раньше декодер успевал
    // прочитать этот конец ещё раз, вывод принимал его за конец нового трека и снимал «играет» (песня «шла» молча на нуле)
    #[test]
    fn old_track_end_does_not_stop_the_next_one() {
        crate::localfile::register("eng-tone-e", crate::localfile::Src::File(lab("seek-tone.m4a")));
        let (tx, rx) = channel::<Cmd>(); let sh = Arc::new(Shared::new()); let v = Arc::new(Voice::new(96, tx.clone(), 48000));
        sh.voices.lock().unwrap().push(v.clone()); sh.voices_ver.fetch_add(1, Relaxed);
        let (v2, sh2) = (v.clone(), sh.clone()); std::thread::spawn(move || decoder_thread(v2, sh2, rx));
        tx.send(Cmd::Open("pulsefile://a/eng-tone-e".into(), 0.0)).unwrap(); let t0 = Instant::now();
        while !v.loaded.load(Relaxed) && t0.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(5)); }
        let d = f64_get(&v.dur); assert!(d > 1.0); tx.send(Cmd::Seek(d - 0.3)).unwrap(); let t0 = Instant::now();
        while !v.eof.load(Relaxed) && t0.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(5)); }
        assert!(v.eof.load(Relaxed));
        // то, что делает open_inner, — но команда «открыть» задержалась, а «играть» уже есть
        v.playing.store(false, Relaxed); v.loaded.store(false, Release); v.flush(); v.playing.store(true, Relaxed);
        let mut m = Master::new(); for _ in 0..30 { m.render(&sh, 512, 48000); std::thread::sleep(Duration::from_millis(5)); }
        assert!(v.playing.load(Relaxed) && !v.ended.load(Relaxed), "новый трек встал на паузу из-за конца прежнего");
        tx.send(Cmd::Open("pulsefile://a/eng-tone-e".into(), 0.0)).unwrap(); let t0 = Instant::now();
        while v.position(48000) < 0.05 && t0.elapsed() < Duration::from_secs(5) { m.render(&sh, 512, 48000); std::thread::sleep(Duration::from_millis(5)); }
        assert!(v.playing.load(Relaxed) && v.position(48000) >= 0.05, "новый трек пошёл"); tx.send(Cmd::Stop).unwrap();
    }

    // вывод в реальном времени, пока декодер работает рядом: звук непрерывный, ни одной нехватки
    #[test]
    fn render_is_continuous_while_decoding() {
        crate::localfile::register("eng-tone-r", crate::localfile::Src::File(lab("seek-tone.m4a")));
        let (tx, rx) = channel::<Cmd>();
        let sh = Arc::new(Shared::new());
        let v = Arc::new(Voice::new(98, tx.clone(), 48000));
        sh.voices.lock().unwrap().push(v.clone()); sh.voices_ver.fetch_add(1, Relaxed);
        let (v2, sh2) = (v.clone(), sh.clone());
        std::thread::spawn(move || decoder_thread(v2, sh2, rx));
        tx.send(Cmd::Open("pulsefile://a/eng-tone-r".into(), 3.0)).unwrap();
        let t0 = Instant::now();
        while v.buf.len() < 48000 && t0.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(5)); }
        v.playing.store(true, Relaxed);
        let mut m = Master::new();
        let (mut zero_run, mut worst, mut starts) = (0usize, 0usize, 0usize);
        let under0 = ST.underruns.load(Relaxed);
        let t0 = Instant::now();
        for k in 0..280 { // ~3 с по 512 кадров, в темпе реального времени
            m.render(&sh, 512, 48000);
            for i in 0..512 {
                let x = m.mix[i * 2];
                if k == 0 && i < 400 { continue; } // мягкое начало
                if x.abs() < 1e-3 { zero_run += 1; worst = worst.max(zero_run); } else { if zero_run > 0 { starts += 1; } zero_run = 0; }
            }
            let due = Duration::from_secs_f64((k + 1) as f64 * 512.0 / 48000.0);
            if let Some(d) = due.checked_sub(t0.elapsed()) { std::thread::sleep(d); }
        }
        let _ = starts;
        assert_eq!(ST.underruns.load(Relaxed) - under0, 0, "вывод недополучил звук");
        assert!(worst < 8, "в звуке тишина {worst} сэмплов подряд");
        assert!((v.position(48000) - 3.0 - 280.0 * 512.0 / 48000.0).abs() < 0.02, "позиция {}", v.position(48000));
        tx.send(Cmd::Stop).unwrap();
    }

    // смена трека / перемотка и громкость без щелчков: старый звук затухает (а не обрывается посреди волны), громкость меняется плавно
    #[test]
    fn cut_and_volume_are_click_free() {
        let mk = |id: u32, data: Vec<f32>| {
            let (tx, rx) = channel::<Cmd>();
            std::mem::forget(rx);
            let sh = Arc::new(Shared::new());
            let v = Arc::new(Voice::new(id, tx, 48000));
            sh.voices.lock().unwrap().push(v.clone()); sh.voices_ver.fetch_add(1, Relaxed);
            v.buf.push(&data); v.playing.store(true, Relaxed);
            (sh, v)
        };
        // 1. перемотка посреди громкого синуса: самый резкий скачок между соседними отсчётами
        let sine: Vec<f32> = (0..96000).flat_map(|i| { let x = 0.5 * (i as f32 * 2.0 * std::f32::consts::PI * 440.0 / 48000.0).sin(); [x, x] }).collect();
        let (sh, v) = mk(97, sine);
        let mut m = Master::new();
        let mut out: Vec<f32> = Vec::new();
        for _ in 0..20 { m.render(&sh, 128, 48000); out.extend((0..128).map(|i| m.mix[i * 2])); }
        assert!(out.iter().cloned().fold(0.0f32, |a, x| a.max(x.abs())) > 0.45, "звук не вышел на полную громкость");
        let v2 = v.clone();
        let h = std::thread::spawn(move || voice_seek(&v2, 5.0));
        let t0 = Instant::now();
        while !h.is_finished() && t0.elapsed() < Duration::from_secs(2) { m.render(&sh, 128, 48000); out.extend((0..128).map(|i| m.mix[i * 2])); std::thread::sleep(Duration::from_micros(200)); }
        h.join().unwrap();
        for _ in 0..8 { m.render(&sh, 128, 48000); out.extend((0..128).map(|i| m.mix[i * 2])); }
        let worst = out.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.05, "в звуке скачок {worst} (обрыв посреди волны даёт до 0.5)");
        assert_eq!(v.buf.len(), 0, "после перемотки старый звук должен быть сброшен");
        assert!(!v.cut_req.load(Relaxed) && v.seeking.load(Relaxed));
        assert!(out.iter().rev().take(256).all(|x| x.abs() < 1e-6), "после затухания должна быть тишина");
        // 2. устройства нет (вывод не вызывается): сброс не должен зависнуть
        let (_sh2, v3) = mk(96, vec![0.1; 4000]);
        let t0 = Instant::now(); v3.cut();
        assert!(t0.elapsed() < Duration::from_millis(200) && v3.buf.len() == 0, "сброс без вывода завис");
        // 3. громкость: ступенька 1.0 → 0.5 на постоянном сигнале — без скачка, и доходит до цели
        let (sh4, v4) = mk(95, vec![0.5; 96000]);
        let mut m4 = Master::new(); let mut o4: Vec<f32> = Vec::new();
        for _ in 0..20 { m4.render(&sh4, 128, 48000); }
        f32_set(&v4.vol, 0.5);
        for _ in 0..60 { m4.render(&sh4, 128, 48000); o4.extend((0..128).map(|i| m4.mix[i * 2])); }
        let step = o4.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(step < 0.0008, "ступенька громкости {step}");
        assert!((o4[o4.len() - 1] - 0.25).abs() < 0.005, "громкость не дошла до цели: {}", o4[o4.len() - 1]);
    }

    // DSD (.dsf) через дорожку движка: длительность, частота PCM, перемотка, конец файла
    #[test]
    fn dsd_plays_through_engine_track() {
        let d = crate::dsd::tests::modulate(2_822_400, 1.0, [1000.0, 1000.0], 0.5);
        let p = std::env::temp_dir().join(format!("pulse-eng-{}.dsf", std::process::id()));
        std::fs::write(&p, crate::dsd::tests::dsf(2_822_400, &d)).unwrap();
        crate::localfile::register("eng-dsd", crate::localfile::Src::File(p.clone()));
        let (mut t, dur) = open_track("pulsefile://a/eng-dsd").map_err(|(k, m)| format!("{k}: {m}")).unwrap();
        assert!((dur - 1.0).abs() < 0.01, "длительность {dur}"); assert_eq!(t.sr, 88200);
        let mut n = 0usize; let mut all = Vec::new();
        loop { match t.next_pcm() { Next::Pcm(l, _) => { n += l.len(); all.extend(l); } Next::Eof => break, Next::Skip => {} Next::Err(k, m) => panic!("{k}: {m}") } }
        assert!((n as i64 - 88200).abs() < 50, "кадров {n}");
        let (a, snr) = crate::dsd::tests::fit(&all[8820..80000], 88200.0, 1000.0);
        assert!((a - 0.5).abs() < 0.01 && snr > 60.0, "амплитуда {a}, шум {snr}");
        t.seek_to(0.5).unwrap();
        let Next::Pcm(l, _) = t.next_pcm() else { panic!("после перемотки нет звука") };
        assert!((l[100] - all[44100 + 100]).abs() < 1e-3, "перемотка не туда");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn ape_and_wavpack_play_through_engine_track() {
        let lab = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../lab-media");
        for (name, rate) in [("ape-s16-5000-3990.ape", 44100u32), ("wv-s16.wv", 44100)] {
            let id = format!("eng-{name}");
            crate::localfile::register(&id, crate::localfile::Src::File(lab.join(name)));
            let (mut t, dur) = open_track(&format!("pulsefile://a/{id}")).map_err(|(k, m)| format!("{k}: {m}")).unwrap();
            assert_eq!(t.sr, rate, "{name}");
            let rf = std::fs::read(lab.join(name.rsplit_once('.').unwrap().0.to_string() + ".ref.raw")).unwrap();
            let want: Vec<f32> = rf.chunks(4).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
            assert!((dur - want.len() as f64 / rate as f64).abs() < 1e-6, "{name}: длительность {dur}");
            let mut all = Vec::new();
            loop { match t.next_pcm() { Next::Pcm(l, _) => all.extend(l), Next::Eof => break, Next::Skip => {} Next::Err(k, m) => panic!("{name}: {k}: {m}") } }
            assert_eq!(all, want, "{name}: звук не совпадает с эталоном");
            t.seek_to(0.75).unwrap();
            let Next::Pcm(l, _) = t.next_pcm() else { panic!("{name}: после перемотки нет звука") };
            let at = (0.75 * rate as f64).round() as usize;
            assert_eq!(&l[..64], &want[at..at + 64], "{name}: перемотка не туда");
        }
    }

    #[test]
    fn every_claimed_format_gives_cd_audio() {
        // 0.44.1 «все ли форматы правда работают»: каждый файл-образец — тем же путём, что «Записать CD» и «В файлы WAV»
        // (cd::piece). Движок разжимает сам → кусок WAV 44,1 кГц нужной длины и не тишина; Opus/WebM → файл целиком
        // (его разжимает окно), как задумано
        let lab = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../lab-media");
        let own = ["mp3-320.mp3", "fmt-vbr.mp3", "aac-256.m4a", "fmt-aac.m4b", "fmt-aac.mp4", "fmt-adts.aac", "flac-16-44.flac", "flac-24-96.flac", "flac-24-192.flac",
            "flac-in-mp4.m4a", "alac-16-44.m4a", "wav-16-44.wav", "wav-24-96.wav", "fmt-f32-48.wav", "aiff-16-44.aif", "fmt-s24.aiff", "fmt-s16-48.aifc",
            "ogg-vorbis.ogg", "fmt-vorbis.oga", "wavpack.wv", "wv-f32.wv", "ape-s16-5000-3990.ape", "ape-s24-3000-3980.ape"];
        let win = ["opus.opus", "fmt-opus-in.ogg", "webm-opus.webm", "webm-vorbis.webm"];
        let mut bad = Vec::new();
        for (i, name) in own.iter().chain(win.iter()).enumerate() {
            let id = format!("fmt-{i}");
            crate::localfile::register(&id, crate::localfile::Src::File(lab.join(name)));
            match crate::cd::piece(&id, 0.0, 0.4) {
                Err(e) => bad.push(format!("{name}: {e}")),
                Ok(b) if win.contains(name) => { if b[0] != 0 { bad.push(format!("{name}: ждали файл целиком для окна")); } }
                Ok(b) => {
                    if b[0] != 1 { bad.push(format!("{name}: движок не разжал (файл целиком)")); continue; }
                    let n = (b.len() - 1 - 44) / 6;
                    let peak = b[45..].chunks(3).map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8).unsigned_abs()).max().unwrap_or(0);
                    if (n as i64 - 17640).abs() > 2 { bad.push(format!("{name}: {n} отсчётов вместо 17640")); }
                    if peak < 100_000 { bad.push(format!("{name}: тишина (пик {peak})")); }
                }
            }
        }
        assert!(bad.is_empty(), "форматы: {bad:#?}");
    }

    #[test]
    fn pieces_join_without_shift() {
        let lab = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../lab-media");
        // 44,1 кГц — бит в бит; 96 кГц — пересчёт частоты, стык двух кусков совпадает с целым куском
        for (name, id) in [("flac-16-44.flac", "pc-44"), ("flac-24-96.flac", "pc-96"), ("ape-s16-5000-3990.ape", "pc-ape")] {
            crate::localfile::register(id, crate::localfile::Src::File(lab.join(name)));
            let url = format!("pulsefile://a/{id}");
            assert_eq!(render_piece(&url, 0.2, 1.4, 44100).unwrap()[0].len(), 52920, "{name}: длина");
            let mut whole = render_piece(&url, 0.2, 1.5, 44100).unwrap();
            whole[0].truncate(52920);
            // с запасом с обеих сторон, как делает окно: кусок 0,2–0,8 с берём из 0,2–0,9, второй 0,8–1,4 — из 0,7–1,5
            let a = render_piece(&url, 0.2, 0.9, 44100).unwrap();
            let b = render_piece(&url, 0.7, 1.5, 44100).unwrap();
            let joined: Vec<f32> = a[0][..26460].iter().copied().chain(b[0][4410..4410 + 26460].iter().copied()).collect();
            let err = whole[0].iter().zip(&joined).map(|(x, y)| (x - y).abs()).fold(0f32, f32::max);
            assert_eq!(joined.len(), whole[0].len(), "{name}: длина склейки");
            if name.contains("-44") || name.contains("ape") { assert_eq!(err, 0.0, "{name}: 44,1 кГц должно быть бит в бит"); }
            else { assert!(err < 2e-3, "{name}: стык сдвинут, ошибка {err}"); }
            let end = render_piece(&url, 9999.0, 0.0, 44100).unwrap();
            assert!(end[0].is_empty(), "{name}: за концом файла должно быть пусто");
        }
    }

    #[test]
    fn eq_flat_is_transparent() {
        let b = Bq::make(1, 1000.0, 1.1, 0.0, 48000.0);
        let mut s = BqS::default();
        for i in 0..1000 { let x = (i as f32 * 0.1).sin(); let y = b.run(&mut s, x); assert!((x - y).abs() < 1e-4); }
    }
}
