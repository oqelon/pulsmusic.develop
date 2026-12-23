// «Своя музыка» — перенос local.js (Electron) на Rust. Та же логика и тот же формат данных:
//  • музыка никуда не копируется: запоминаем выбранные папки и найденное в них (local-library.json — тот же вид,
//    что у Electron-версии, поэтому её библиотека переносится как есть: те же номера треков «loc:…», лайки и
//    плейлисты со своей музыкой остаются рабочими);
//  • окно получает звук и обложки по адресам pulsefile://a/<id> и pulsefile://c/<id> (localfile.rs) — отдаются
//    только найденные в выбранных папках файлы;
//  • теги читаем сами, как local.js: FLAC (STREAMINFO, Vorbis-комментарии, картинка, встроенный CUE), MP3 (ID3v2
//    2.2–2.4, ID3v1, длительность по Xing/VBRI/битрейту; «латиница» в русских файлах — это Windows-1251), Ogg
//    (Vorbis, Opus), M4A (AAC, ALAC), WAV, AIFF, APE/WavPack (заголовки и APEv2), DSD (DSF/DFF);
//  • CUE (UTF-8 / Windows-1251 / UTF-16), альбомы одним файлом, образы ISO 9660/Joliet и BIN/IMG+CUE;
//  • обложка: из файла (лицевая), из папки, по ссылке в .nfo/.cue/.m3u/.xml/.json рядом, у соседей по альбому
//    (порядок и причины — у choose_cover; сами картинки разбирает art.rs).
//
// Модуль без зависимостей от Tauri (проверяется отдельно); команды окна — в lib.rs.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::art::{self, is_back, is_front, is_rear, norm};

pub const PV: u64 = 5;   // 5 (23.12): другое чтение обложек — теги перечитываются один раз
const MAX_FILES: usize = 150_000;   // считаются и картинки, и тексты рядом с музыкой
const MAX_DEPTH: usize = 14;
pub const VSEP: &str = "::";

pub fn audio_codec(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "flac" => "FLAC", "mp3" => "MP3", "m4a" | "m4b" | "mp4" | "aac" => "AAC", "ogg" | "oga" => "OGG", "opus" => "OPUS", "wav" => "WAV",
        "webm" | "weba" => "WEBM", "ape" => "APE", "wv" => "WavPack", "aif" | "aiff" | "aifc" => "AIFF", "dsf" => "DSF", "dff" => "DFF",
        _ => return None,
    })
}
fn is_img(name: &str) -> bool { art::IMG_EXT.contains(&ext_of(name).as_str()) || (ext_of(name).is_empty() && ["cover", "folder", "front"].contains(&base(name).to_lowercase().trim_start_matches('.'))) }
/// тексты рядом с музыкой, где бывает ссылка на обложку
fn is_side(name: &str) -> bool { let l = name.to_lowercase(); ["nfo", "info", "cue", "m3u", "m3u8", "xml", "json", "xspf", "pls", "wpl", "asx"].contains(&ext_of(name).as_str()) || l == "desktop.ini" || l == ".directory" }
/// скрытые «.folder.jpg», «.cover.png» пишут плееры; «._cover.jpg» — служебный файл Mac, не картинка
fn hidden_ok(name: &str) -> bool { let l = name.to_lowercase(); l == ".directory" || (is_img(name) && [".folder", ".cover", ".front", ".album"].iter().any(|p| l.starts_with(p))) }
fn ext_of(p: &str) -> String { let b = p.rsplit(['/', '\\']).next().unwrap_or(p); match b.rfind('.') { Some(i) if i > 0 => b[i + 1..].to_lowercase(), _ => String::new() } }
fn base(p: &str) -> &str { p.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(p) }
fn dirname(p: &str) -> String {
    let t = p.trim_end_matches(['/', '\\']);
    match t.rfind(['/', '\\']) { Some(0) => "/".into(), Some(i) if cfg!(windows) && t[..i].ends_with(':') => format!("{}\\", &t[..i]), Some(i) => t[..i].to_string(), None => ".".into() }
}
/// разделитель папок, как у path.join в Electron-версии: от него зависит номер трека (отпечаток пути) — и лайки своих треков
pub const SEP: char = if cfg!(windows) { '\\' } else { '/' };
fn sep_fix(n: &str) -> String { n.replace(['/', '\\'], &SEP.to_string()) }
fn stem(p: &str) -> String { let b = base(p); match b.rfind('.') { Some(i) if i > 0 => b[..i].to_string(), _ => b.to_string() } }
fn join(d: &str, n: &str) -> String { if d.ends_with(['/', '\\']) { format!("{d}{n}") } else { format!("{d}{SEP}{n}") } }

// ——— SHA-1 (номера файлов те же, что у Electron: sha1(путь в нижнем регистре)[..16]) ———
pub fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let ml = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec(); msg.push(0x80); while msg.len() % 64 != 56 { msg.push(0); } msg.extend_from_slice(&ml.to_be_bytes());
    for ch in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 { w[i] = u32::from_be_bytes([ch[i * 4], ch[i * 4 + 1], ch[i * 4 + 2], ch[i * 4 + 3]]); }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i { 0..=19 => ((b & c) | (!b & d), 0x5A827999), 20..=39 => (b ^ c ^ d, 0x6ED9EBA1), 40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC), _ => (b ^ c ^ d, 0xCA62C1D6u32) };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d; d = c; c = b.rotate_left(30); b = a; a = t;
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b); h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d); h[4] = h[4].wrapping_add(e);
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}
pub fn fid(p: &str) -> String { sha1_hex(p.to_lowercase().as_bytes())[..16].to_string() }

// ——— текст ———
const CP1251: [u16; 128] = [0x402,0x403,0x201A,0x453,0x201E,0x2026,0x2020,0x2021,0x20AC,0x2030,0x409,0x2039,0x40A,0x40C,0x40B,0x40F,0x452,0x2018,0x2019,0x201C,0x201D,0x2022,0x2013,0x2014,0xFFFD,0x2122,0x459,0x203A,0x45A,0x45C,0x45B,0x45F,0xA0,0x40E,0x45E,0x408,0xA4,0x490,0xA6,0xA7,0x401,0xA9,0x404,0xAB,0xAC,0xAD,0xAE,0x407,0xB0,0xB1,0x406,0x456,0x491,0xB5,0xB6,0xB7,0x451,0x2116,0x454,0xBB,0x458,0x405,0x455,0x457,0x410,0x411,0x412,0x413,0x414,0x415,0x416,0x417,0x418,0x419,0x41A,0x41B,0x41C,0x41D,0x41E,0x41F,0x420,0x421,0x422,0x423,0x424,0x425,0x426,0x427,0x428,0x429,0x42A,0x42B,0x42C,0x42D,0x42E,0x42F,0x430,0x431,0x432,0x433,0x434,0x435,0x436,0x437,0x438,0x439,0x43A,0x43B,0x43C,0x43D,0x43E,0x43F,0x440,0x441,0x442,0x443,0x444,0x445,0x446,0x447,0x448,0x449,0x44A,0x44B,0x44C,0x44D,0x44E,0x44F];
pub fn cp1251(b: &[u8]) -> String { b.iter().map(|&c| if c < 0x80 { c as char } else { char::from_u32(CP1251[(c - 0x80) as usize] as u32).unwrap_or('\u{FFFD}') }).collect() }
fn utf16(b: &[u8], le: bool) -> String { let u: Vec<u16> = b.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect(); String::from_utf16_lossy(&u) }
pub fn text_auto(b: &[u8]) -> String {
    if b.starts_with(&[0xef, 0xbb, 0xbf]) { return String::from_utf8_lossy(&b[3..]).into(); }
    if b.starts_with(&[0xff, 0xfe]) { return utf16(&b[2..], true); }
    match std::str::from_utf8(b) { Ok(s) => s.to_string(), Err(_) => cp1251(b) }
}
fn clean(s: &str) -> String { s.trim_end_matches('\0').chars().map(|c| if (c as u32) < 0x20 { ' ' } else { c }).collect::<String>().trim().to_string() }
fn first0(s: String) -> String { s.split('\0').next().unwrap_or("").to_string() }

// ——— чтение ———
pub trait Rs: Read + Seek {}
impl<T: Read + Seek> Rs for T {}
fn read_at(r: &mut dyn Rs, pos: u64, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    if r.seek(SeekFrom::Start(pos)).is_err() { return vec![]; }
    let mut got = 0; while got < len { match r.read(&mut b[got..]) { Ok(0) | Err(_) => break, Ok(n) => got += n } }
    b.truncate(got); b
}
fn u32be(b: &[u8], o: usize) -> u32 { b.get(o..o + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap())).unwrap_or(0) }
fn u32le(b: &[u8], o: usize) -> u32 { b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0) }
fn u16be(b: &[u8], o: usize) -> u16 { b.get(o..o + 2).map(|x| u16::from_be_bytes(x.try_into().unwrap())).unwrap_or(0) }
fn u16le(b: &[u8], o: usize) -> u16 { b.get(o..o + 2).map(|x| u16::from_le_bytes(x.try_into().unwrap())).unwrap_or(0) }
fn latin(b: &[u8]) -> String { b.iter().map(|&c| c as char).collect() }

#[derive(Default, Debug, Clone)]
pub struct Pic { pub ty: u32, pub w: u32, pub h: u32, pub ext: &'static str, pub web: bool, pub data: Vec<u8> }
#[derive(Default, Debug)]
pub struct Meta { pub codec: String, pub sr: u32, pub ch: u32, pub bits: u32, pub dur: f64, pub kbps: u32, pub vbr: bool, pub tags: BTreeMap<String, String>, pub pic: Option<Pic>, pub back: Option<Pic>, pub video: bool, pub audio: bool }

impl Meta {
    /// нужна ли ещё картинка такого типа (чтобы зря не читать большие)
    fn wants(&self, ty: u32) -> bool { (ty == 4 && self.back.is_none()) || self.pic.as_ref().map(|c| art::rank(ty) < art::rank(c.ty) || c.w.min(c.h) < SMALL).unwrap_or(true) }
    /// Картинка из тега: чистим, узнаём настоящий формат и размер; битая не берётся — остаётся очередь следующей.
    /// note — подпись или имя: «Cover (back)» с типом «лицевая» встречается часто.
    fn add_pic(&mut self, ty: u32, note: &str, d: &[u8]) {
        if d.len() < 40 { return; } let n = note.to_lowercase(); let ty = if (ty == 3 || ty == 0) && !is_front(&n) { if is_rear(&n) { 4 } else if ty == 0 && is_back(&n) { 5 } else if ty == 0 && art::has_word(&n, "cover") { 3 } else { ty } } else if ty == 0 { 3 } else { ty };
        if !self.wants(ty) { return; }
        let Some((data, m)) = art::clean(d) else { return }; if !m.kind.usable() { return; }
        let p = Pic { ty, w: m.w, h: m.h, ext: m.kind.ext(), web: m.kind.web(), data };
        if ty == 4 && self.back.is_none() { self.back = Some(p.clone()); }
        let small = |p: &Pic| p.w > 0 && p.w.min(p.h) < SMALL;
        let take = match &self.pic { None => true, Some(c) => { let (a, b) = (art::rank(p.ty), art::rank(c.ty)); if small(c) && !small(&p) && a < 5.0 { true } else if small(&p) && !small(c) && b < 5.0 { false } else { a < b || (a == b && small(c) && p.w > c.w) } } };
        if take { self.pic = Some(p); }
    }
}
/// меньше стольки точек — это значок, а не обложка: уступает картинке крупнее
const SMALL: u32 = 200;
/// блок картинки FLAC (он же в METADATA_BLOCK_PICTURE) → тип, подпись, начало и длина данных
fn pic_head(b: &[u8]) -> Option<(u32, String, usize, usize)> {
    let ty = u32be(b, 0); let ml = u32be(b, 4) as usize; if ml > 256 { return None; }
    let dl = u32be(b, 8 + ml) as usize; if dl > 64 << 10 { return None; }
    let desc = String::from_utf8_lossy(b.get(12 + ml..12 + ml + dl)?).to_string(); let o = 12 + ml + dl + 16; if o + 4 > b.len() { return None; }
    Some((ty.min(255), desc, o + 4, u32be(b, o) as usize))
}
fn add_block(m: &mut Meta, b: &[u8]) {
    match pic_head(b) { Some((ty, desc, o, n)) if o < b.len() => m.add_pic(ty, &desc, &b[o..o.saturating_add(n.max(100)).min(b.len())]), _ => m.add_pic(0, "", b) }   // заголовок испорчен — ищем саму картинку
}
fn vorbis_comments(b: &[u8], mut o: usize, m: &mut Meta) {
    let vl = u32le(b, o) as usize; o += 4 + vl; let n = u32le(b, o); o += 4;
    for _ in 0..n.min(100_000) {
        if o + 4 > b.len() { break; }
        let l = u32le(b, o) as usize; o += 4; let Some(item) = b.get(o..o + l) else { break }; o += l;
        let Some(e) = item.iter().position(|&c| c == b'=') else { continue };
        let key = latin(&item[..e]).to_uppercase();
        if ["METADATA_BLOCK_PICTURE", "COVERART", "COVER ART", "COVER", "ALBUMART", "ALBUM ART", "PICTURE"].contains(&key.as_str()) && item.len() > 200 {
            let raw = art::b64(&item[e + 1..]); if key == "METADATA_BLOCK_PICTURE" { add_block(m, &raw); } else { m.add_pic(3, "", &raw); }
        } else if !m.tags.contains_key(&key) { m.tags.insert(key, String::from_utf8_lossy(&item[e + 1..]).to_string()); }
    }
}
fn syncsafe(b: &[u8], o: usize) -> usize { b.get(o..o + 4).map(|x| ((x[0] as usize & 0x7f) << 21) | ((x[1] as usize & 0x7f) << 14) | ((x[2] as usize & 0x7f) << 7) | (x[3] as usize & 0x7f)).unwrap_or(0) }

fn flac_meta(r: &mut dyn Rs, size: u64) -> Option<Meta> {
    let mut pos = 0u64; let h = read_at(r, 0, 10);
    let mut id3 = Meta::default(); if h.starts_with(b"ID3") { pos = id3v2(r, 0, &mut id3); }   // тег ID3 перед FLAC — не по правилам, но бывает
    if read_at(r, pos, 4) != b"fLaC" { return None; }
    pos += 4; let mut m = Meta { codec: "FLAC".into(), ..Default::default() }; let mut last = false; let mut guard = 0;
    while !last && guard < 64 && pos < size {
        guard += 1;
        let bh = read_at(r, pos, 4); if bh.len() < 4 { break; }
        last = bh[0] & 0x80 != 0; let ty = bh[0] & 0x7f; let len = ((bh[1] as usize) << 16) | ((bh[2] as usize) << 8) | bh[3] as usize; pos += 4;
        if ty == 0 && len >= 18 {
            let b = read_at(r, pos, 18);
            if b.len() == 18 {
                m.sr = ((b[10] as u32) << 12) | ((b[11] as u32) << 4) | (b[12] as u32 >> 4); m.ch = ((b[12] as u32 >> 1) & 7) + 1; m.bits = (((b[12] as u32 & 1) << 4) | (b[13] as u32 >> 4)) + 1;
                let total = (b[13] as u64 & 0x0f) * 4294967296 + u32be(&b, 14) as u64; if m.sr > 0 { m.dur = total as f64 / m.sr as f64; }
            }
        } else if ty == 4 && len < 32 << 20 { let b = read_at(r, pos, len); vorbis_comments(&b, 0, &mut m); }
        else if ty == 6 && len > 32 {
            // сперва только начало блока: какая это картинка и нужна ли она — большие зря не читаем
            let head = read_at(r, pos, len.min(1024));
            match pic_head(&head) {
                Some((t, desc, o, n)) => {
                    if m.wants(t) || !desc.is_empty() { let d = read_at(r, pos + o as u64, n.max(len.saturating_sub(o)).min(MAX_PIC)); let d = &d[..n.max(100).min(d.len())]; m.add_pic(t, &desc, d); }
                    // картинка больше 16 МБ не влезает в длину блока: настоящий конец — по длине картинки
                    if o + n > len && n < MAX_PIC { let e = pos + (o + n) as u64; let nx = read_at(r, e, 4); if nx.len() == 4 && (nx[0] & 0x7f <= 6 || (last && nx[0] == 0xff)) { pos = e; continue; } }
                }
                None => { let d = read_at(r, pos, len.min(MAX_PIC)); m.add_pic(0, "", &d); }
            }
        }
        pos += len as u64;
    }
    if m.dur > 0.0 { m.kbps = ((size * 8) as f64 / m.dur / 1000.0).round() as u32; }
    fill(&mut m, id3); Some(m)
}
const MAX_PIC: usize = 64 << 20;
/// чего нет в основных тегах — берём из запасных
fn fill(m: &mut Meta, t: Meta) {
    if m.pic.as_ref().map(|p| art::rank(p.ty) >= 2.0 || p.w.min(p.h) < SMALL).unwrap_or(true) { if let Some(p) = t.pic { if m.pic.as_ref().map(|c| art::rank(p.ty) < art::rank(c.ty) || p.w > c.w).unwrap_or(true) { m.pic = Some(p); } } }
    if m.back.is_none() { m.back = t.back; }
    if !m.tags.contains_key("TITLE") || !m.tags.contains_key("ALBUM") { for (k, v) in t.tags { if !v.is_empty() { m.tags.entry(k).or_insert(v); } } }
}

fn id3_text(b: &[u8], enc: u8) -> String {
    let s = match enc {
        1 => { let le = !(b.len() >= 2 && b[0] == 0xfe && b[1] == 0xff); let body = if b.len() >= 2 && (b[0] == 0xff || b[0] == 0xfe) { &b[2..] } else { b }; utf16(body, le) }
        2 => utf16(b, false),
        3 => String::from_utf8_lossy(b).to_string(),
        _ => cp1251(b), // «латиница» по стандарту, но русские файлы почти всегда в Windows-1251
    };
    clean(&first0(s))
}
/// сжатый кадр ID3 (zlib)
fn unzip(b: &[u8]) -> Option<Vec<u8>> { let mut o = Vec::new(); flate2::read::ZlibDecoder::new(b).take(MAX_PIC as u64).read_to_end(&mut o).ok()?; Some(o) }
fn de_unsync(b: &[u8]) -> Vec<u8> { let mut o = Vec::with_capacity(b.len()); let mut i = 0; while i < b.len() { o.push(b[i]); if b[i] == 0xff && b.get(i + 1) == Some(&0) { i += 1; } i += 1; } o }
fn id3_map(id: &str) -> Option<&'static str> {
    Some(match id { "TIT2" | "TT2" => "TITLE", "TPE1" | "TP1" => "ARTIST", "TPE2" | "TP2" => "ALBUMARTIST", "TALB" | "TAL" => "ALBUM", "TRCK" | "TRK" => "TRACKNUMBER", "TPOS" | "TPA" => "DISCNUMBER", "TYER" | "TYE" | "TDRC" => "DATE", "TCON" | "TCO" => "GENRE", _ => return None })
}
/// ID3v2 в начале: теги и картинка; → размер тега (с заголовком)
fn id3v2(r: &mut dyn Rs, at: u64, m: &mut Meta) -> u64 {
    let h = read_at(r, at, 10);
    if !h.starts_with(b"ID3") || h.len() < 10 { return 0; }
    let ver = h[3]; let tsize = syncsafe(&h, 6); let start = 10 + tsize as u64 + if h[5] & 0x10 != 0 { 10 } else { 0 };
    let mut b = read_at(r, at + 10, tsize.min(MAX_PIC)); let mut o = 0usize;
    let unsync_all = h[5] & 0x80 != 0;
    if unsync_all && ver < 4 { b = de_unsync(&b); }
    if h[5] & 0x40 != 0 && ver >= 3 { o += if ver == 4 { syncsafe(&b, 0) } else { u32be(&b, 0) as usize + 4 }; }
    let small = ver == 2;
    while o + if small { 6 } else { 10 } < b.len() {
        let id = latin(&b[o..o + if small { 3 } else { 4 }]);
        if !id.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) { break; }
        let len = if small { ((b[o + 3] as usize) << 16) | ((b[o + 4] as usize) << 8) | b[o + 5] as usize } else if ver == 4 {
            // старый iTunes писал в версии 2.4 длины по-старому: верна та, после которой идёт следующий кадр или конец
            let (ss, pl) = (syncsafe(&b, o + 4), u32be(&b, o + 4) as usize);
            let fits = |l: usize| { let e = o + 10 + l; e == b.len() || (e < b.len() && (b[e] == 0 || b.get(e..e + 4).map(|x| x.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())).unwrap_or(false))) };
            if ss != pl && !fits(ss) && fits(pl) { pl } else { ss }
        } else { u32be(&b, o + 4) as usize };
        let fl = if small { 0 } else { b[o + 9] };
        o += if small { 6 } else { 10 }; if len == 0 { continue; }
        let isp = id == "APIC" || id == "PIC" || id == "GEOB"; if o + len > b.len() && !isp { break; }   // картинка в конце тега с неверной длиной — берём, что есть
        if !isp && id3_map(&id).is_none() { o += len; continue; }
        let mut f: Vec<u8> = b[o..(o + len).min(b.len())].to_vec(); o += len;
        if ver == 4 { if fl & 0x04 != 0 { continue; } if fl & 0x40 != 0 && !f.is_empty() { f.remove(0); } if fl & 0x01 != 0 && f.len() >= 4 { f.drain(..4); } if fl & 0x02 != 0 || unsync_all { f = de_unsync(&f); } if fl & 0x08 != 0 { match unzip(&f) { Some(x) => f = x, None => continue } } }
        else if ver == 3 { if fl & 0x40 != 0 { continue; } if fl & 0x80 != 0 { match f.get(4..).and_then(unzip) { Some(x) => f = x, None => continue } } if fl & 0x20 != 0 && !f.is_empty() { f.remove(0); } }
        if f.is_empty() { continue; }
        if let Some(k) = id3_map(&id) { let v = id3_text(&f[1..], f[0]); if !v.is_empty() && !m.tags.contains_key(k) { m.tags.insert(k.into(), v); } }
        else if id == "GEOB" { let t = latin(&f[1..f.len().min(40)]).to_lowercase(); if t.starts_with("image/") { m.add_pic(0, "", &f); } }   // картинка вложением
        else if id == "APIC" || id == "PIC" {
            let enc = f[0]; let mut p; if id == "PIC" { p = 4; } else { p = f[1..].iter().position(|&c| c == 0).map(|x| x + 2).unwrap_or(1); }
            if p >= f.len() { continue; }
            let ty = f[p] as u32; p += 1; let d0 = p;
            if enc == 1 || enc == 2 { while p + 1 < f.len() && (f[p] != 0 || f[p + 1] != 0) { p += 2; } p += 2; } else { p = f[p.min(f.len())..].iter().position(|&c| c == 0).map(|x| p + x + 1).unwrap_or(p); }
            let desc = f.get(d0..p.min(f.len()).min(d0 + 400)).map(|x| id3_text(x, enc)).unwrap_or_default();
            let data = f.get(p..).unwrap_or(&[]);
            if art::sniff(data).is_some() || art::clean(data).is_some() { m.add_pic(ty, &desc, data); } else { m.add_pic(ty, "", &f[1..]); }   // подпись записана не по правилам — ищем саму картинку
        }
    }
    // кадры сбились, но картинка в теге есть
    if m.pic.is_none() { if let Some(i) = b.windows(4).position(|w| w == b"APIC").or_else(|| b.windows(4).position(|w| &w[..3] == b"PIC" && w[3] == 0)) { if let Some((at, _)) = art::find(&b, i, 65536) { m.add_pic(0, "", &b[at..]); } }
    }
    start
}
fn mp3_meta(r: &mut dyn Rs, size: u64) -> Meta {
    let mut m = Meta { codec: "MP3".into(), ..Default::default() };
    let mut start = id3v2(r, 0, &mut m).min(size);
    for _ in 0..4 { let mut t = Meta::default(); let n = id3v2(r, start, &mut t); if n == 0 || start + n > size { break; } start += n; fill(&mut m, t); }   // второй тег сразу за первым
    if m.pic.is_none() || !m.tags.contains_key("TITLE") {   // теги в конце файла: ID3v2 с подписью «3DI» и APEv2 (foobar2000, Mp3tag)
        let mut end = size; if size > 128 && read_at(r, size - 128, 3) == b"TAG" { end -= 128; }
        if end > 20 { let f = read_at(r, end - 10, 10); if f.starts_with(b"3DI") { let n = syncsafe(&f, 6) as u64 + 20; if n <= end { let mut t = Meta::default(); id3v2(r, end - n, &mut t); fill(&mut m, t); } } }
        let mut t = Meta::default(); if ape_v2(r, end, &mut t) { fill(&mut m, t); }
    }
    if !m.tags.contains_key("TITLE") && size > 128 {
        let t = read_at(r, size - 128, 128);
        if t.starts_with(b"TAG") && t.len() == 128 {
            let g = |a: usize, b2: usize| clean(&cp1251(&t[a..b2]));
            m.tags.insert("TITLE".into(), g(3, 33)); m.tags.entry("ARTIST".into()).or_insert(g(33, 63)); m.tags.entry("ALBUM".into()).or_insert(g(63, 93)); m.tags.entry("DATE".into()).or_insert(g(93, 97));
            if t[125] == 0 && t[126] != 0 { m.tags.insert("TRACKNUMBER".into(), t[126].to_string()); }
        }
    }
    let b = read_at(r, start, 64 * 1024);
    let mut i = 0;
    while i + 4 < b.len() {
        if b[i] != 0xff || b[i + 1] & 0xe0 != 0xe0 { i += 1; continue; }
        let v = (b[i + 1] >> 3) & 3; let layer = (b[i + 1] >> 1) & 3; let bi = (b[i + 2] >> 4) as usize; let si = ((b[i + 2] >> 2) & 3) as usize; let mono = (b[i + 3] >> 6) == 3;
        if v == 1 || layer != 1 || bi == 0 || bi == 15 || si == 3 { i += 1; continue; }
        let v1 = v == 3; let srs = if v1 { [44100, 48000, 32000] } else if v == 2 { [22050, 24000, 16000] } else { [11025, 12000, 8000] };
        let brs: [u32; 15] = if v1 { [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320] } else { [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160] };
        m.sr = srs[si]; let spf = if v1 { 1152.0 } else { 576.0 }; m.ch = if mono { 1 } else { 2 };
        let xo = i + 4 + if v1 { if mono { 17 } else { 32 } } else if mono { 9 } else { 17 };
        let tag = b.get(xo..xo + 4).map(latin).unwrap_or_default();
        if (tag == "Xing" || tag == "Info") && b.get(xo + 7).map(|x| x & 1 != 0).unwrap_or(false) { let frames = u32be(&b, xo + 8) as f64; m.dur = frames * spf / m.sr as f64; m.vbr = tag == "Xing"; }
        else if b.get(i + 36..i + 40) == Some(b"VBRI") { let frames = u32be(&b, i + 36 + 14) as f64; m.dur = frames * spf / m.sr as f64; m.vbr = true; }
        else { m.kbps = brs[bi]; m.dur = (size.saturating_sub(start + i as u64) * 8) as f64 / (brs[bi] as f64 * 1000.0); }
        break;
    }
    if m.dur > 0.0 && m.kbps == 0 { m.kbps = ((size.saturating_sub(start) * 8) as f64 / m.dur / 1000.0).round() as u32; }
    m
}

fn ogg_meta(r: &mut dyn Rs, size: u64, opus_ext: bool) -> Meta {
    let mut m = Meta { codec: if opus_ext { "OPUS" } else { "OGG" }.into(), ..Default::default() };
    let (mut pos, mut pkt, mut pkts): (u64, Vec<u8>, Vec<Vec<u8>>) = (0, vec![], vec![]);
    let (mut rate, mut pre, mut opus) = (0u32, 0u32, false);
    let limit = size.min(40 << 20);
    let (mut serial, mut want) = (None::<u32>, 3usize);
    while pos < limit && pkts.len() < want {
        let h = read_at(r, pos, 27 + 255); if h.len() < 27 || &h[0..4] != b"OggS" { break; }
        let ns = h[26] as usize; if h.len() < 27 + ns { break; }
        let seg = h[27..27 + ns].to_vec(); let dpos = pos + 27 + ns as u64; let total: usize = seg.iter().map(|&x| x as usize).sum();
        pos = dpos + total as u64; let sn = u32le(&h, 14);
        // в файле бывает и другая дорожка (видео, «скелет»): берём только страницы звука
        if serial.is_none() { let d = read_at(r, dpos, 16); if d.starts_with(b"OpusHead") || d.starts_with(b"\x01vorbis") || d.starts_with(b"Speex") { serial = Some(sn); } else if d.starts_with(b"\x7fFLAC") { serial = Some(sn); want = 1 + match u16be(&d, 7) { 0 => 32, n => n.min(64) as usize }; } }
        if serial != Some(sn) { continue; }
        let data = read_at(r, dpos, total); let mut o = 0;
        for &s in &seg { pkt.extend_from_slice(data.get(o..o + s as usize).unwrap_or(&[])); o += s as usize; if s < 255 { pkts.push(std::mem::take(&mut pkt)); if pkts.len() >= want { break; } } }
    }
    // FLAC в Ogg: пакеты — те же блоки, что в обычном FLAC
    if pkts.first().map(|p| p.starts_with(b"\x7fFLAC")).unwrap_or(false) {
        m.codec = "FLAC".into(); let b = &pkts[0]; if b.len() >= 13 + 4 + 18 { let i = &b[17..]; m.sr = ((i[10] as u32) << 12) | ((i[11] as u32) << 4) | (i[12] as u32 >> 4); m.ch = ((i[12] as u32 >> 1) & 7) + 1; m.bits = (((i[12] as u32 & 1) << 4) | (i[13] as u32 >> 4)) + 1; let t = (i[13] as u64 & 15) * 4294967296 + u32be(i, 14) as u64; if m.sr > 0 { m.dur = t as f64 / m.sr as f64; } }
        for p in &pkts[1..] { if p.len() < 5 || p[0] == 0xff { break; } match p[0] & 0x7f { 4 => vorbis_comments(p, 4, &mut m), 6 => add_block(&mut m, &p[4..]), _ => {} } if p[0] & 0x80 != 0 { break; } }
    }
    for p in &pkts {
        if p.starts_with(b"OpusHead") { opus = true; m.codec = "OPUS".into(); m.ch = p.get(9).copied().unwrap_or(2) as u32; pre = u16le(p, 10) as u32; rate = 48000; m.sr = u32le(p, 12).max(1).min(384000); if m.sr == 1 { m.sr = 48000; } }
        else if p.first() == Some(&1) && p.get(1..7) == Some(b"vorbis") { m.ch = p.get(11).copied().unwrap_or(2) as u32; rate = u32le(p, 12); m.sr = rate; m.codec = "OGG".into(); }
        else if p.starts_with(b"OpusTags") { vorbis_comments(p, 8, &mut m); }
        else if p.first() == Some(&3) && p.get(1..7) == Some(b"vorbis") { vorbis_comments(p, 7, &mut m); }
    }
    if rate > 0 {
        let n = size.min(65536); let tail = read_at(r, size - n, n as usize);
        if let Some(at) = tail.windows(4).rposition(|w| w == b"OggS") { if at + 14 <= tail.len() { let g = u64::from_le_bytes(tail[at + 6..at + 14].try_into().unwrap()); if g > 0 && g < u64::MAX / 2 { m.dur = g.saturating_sub(if opus { pre as u64 } else { 0 }) as f64 / rate as f64; } } }
    }
    if m.dur > 0.0 { m.kbps = ((size * 8) as f64 / m.dur / 1000.0).round() as u32; }
    m
}

/// Коробки MP4 внутри [from, to): (тип, начало содержимого, конец). Неверная длина — дальше не идём.
fn kids(b: &[u8], from: usize, to: usize, cb: &mut dyn FnMut(&[u8], usize, usize)) {
    let mut o = from; let to = to.min(b.len());
    while o + 8 <= to {
        let mut l = u32be(b, o) as usize; let t = &b[o + 4..o + 8]; let mut hl = 8;
        if l == 1 { let Some(x) = b.get(o + 8..o + 16) else { break }; l = u64::from_be_bytes(x.try_into().unwrap()).min(usize::MAX as u64 / 2) as usize; hl = 16; } else if l == 0 { l = to - o; }
        if l < hl { break; }
        let e = (o + l).min(to); cb(t, o + hl, e); if o + l >= to { break; } o += l;
    }
}
#[derive(Default)]
struct Trak { sound: bool, vide: bool, still: bool, entry: [u8; 4], ch: u32, bits: u32, sr: u32, size: u32, count: u32, off: u64 }
fn mp4_meta(r: &mut dyn Rs, size: u64) -> Meta {
    let mut m = Meta { codec: "AAC".into(), ..Default::default() };
    let mut pos = 0u64; let mut moov: Option<Vec<u8>> = None; let mut outer: Vec<Vec<u8>> = vec![]; let mut guard = 0;
    while pos + 8 <= size && guard < 100_000 {
        guard += 1; let h = read_at(r, pos, 16); if h.len() < 8 { break; }
        let mut len = u32be(&h, 0) as u64; let ty = &h[4..8]; let mut hl = 8;
        if len == 1 { len = h.get(8..16).map(|x| u64::from_be_bytes(x.try_into().unwrap())).unwrap_or(0); hl = 16; } else if len == 0 { len = size - pos; }
        if len < hl { break; }
        let whole = |r: &mut dyn Rs| read_at(r, pos + hl, (len - hl).min(size.saturating_sub(pos + hl)).min(128 << 20) as usize);
        if ty == b"moov" { moov = Some(whole(r)); }
        else if (ty == b"meta" || ty == b"udta") && outer.len() < 4 { let mut b = ((len as u32).to_be_bytes()).to_vec(); b[0..4].copy_from_slice(&0u32.to_be_bytes()); b.extend(ty); b.extend(whole(r)); outer.push(b); }   // теги рядом с moov, а не внутри
        let Some(n) = pos.checked_add(len) else { break }; pos = n;
    }
    fn trak(b: &[u8], from: usize, to: usize, t: &mut Trak) {
        kids(b, from, to, &mut |k, a, z| match k {
            b"mdia" | b"minf" | b"stbl" => trak(b, a, z, t),
            b"hdlr" => match b.get(a + 8..a + 12) { Some(b"soun") => t.sound = true, Some(b"vide") => t.vide = true, _ => {} },
            b"stsd" => {
                let e = b.get(a + 12..a + 16).unwrap_or(&[0; 4]); t.entry.copy_from_slice(e); t.ch = u16be(b, a + 32) as u32; t.bits = u16be(b, a + 34) as u32; t.sr = u16be(b, a + 40) as u32;
                // видеодорожка из одних картинок (JPEG/PNG), а не кино: у mp4v вид записан в esds (0x6C, 0x6D)
                t.still = [&b"jpeg"[..], b"png ", b"mjpa", b"mjpb", b"MJPG"].contains(&e) || (e == b"mp4v" && b.get(a..z).map(|s| s.windows(4).position(|w| w == b"esds").map(|i| s[i..].iter().take(40).skip(8).zip(s[i..].iter().skip(9)).any(|(&x, &y)| (x == 0x6c || x == 0x6d) && y & 3 == 1)).unwrap_or(false)).unwrap_or(false));
            }
            b"stsz" => { let one = u32be(b, a + 4); t.count = u32be(b, a + 8); t.size = if one > 0 { one } else { u32be(b, a + 12) }; }
            b"stco" => t.off = u32be(b, a + 8) as u64,
            b"co64" => t.off = (u32be(b, a + 8) as u64) << 32 | u32be(b, a + 12) as u64,
            _ => {}
        });
    }
    fn walk(mv: &[u8], from: usize, to: usize, m: &mut Meta, tr: &mut Vec<Trak>, depth: u32) {
        if depth > 8 { return; }
        kids(mv, from, to, &mut |t, a, z| {
            match t {
                b"mvhd" => { let (ts, d) = if mv.get(a) == Some(&1) { (u32be(mv, a + 20), (u32be(mv, a + 24) as f64) * 4294967296.0 + u32be(mv, a + 28) as f64) } else { (u32be(mv, a + 12), u32be(mv, a + 16) as f64) }; if ts > 0 { m.dur = d / ts as f64; } }
                b"trak" => { let mut t = Trak::default(); trak(mv, a, z, &mut t); if tr.len() < 64 { tr.push(t); } walk(mv, a, z, m, tr, depth + 1); }
                b"udta" | b"ilst" => walk(mv, a, z, m, tr, depth + 1),
                // meta: обычно 4 байта версии перед коробками, а у QuickTime их нет — теги с обложкой раньше терялись
                b"meta" => { let known = |o: usize| mv.get(o + 4..o + 8).map(|k| [&b"hdlr"[..], b"ilst", b"keys", b"free", b"ID32", b"mhdr"].contains(&k)).unwrap_or(false); walk(mv, if !known(a + 4) && known(a) { a } else { a + 4 }, z, m, tr, depth + 1) }
                b"ID32" => { let mut c = std::io::Cursor::new(mv.get(a + 6..z).unwrap_or(&[])); let mut x = Meta::default(); id3v2(&mut c, 0, &mut x); fill(m, x); }
                _ => {
                    let key = match t { b"\xa9nam" => Some("TITLE"), b"\xa9ART" => Some("ARTIST"), b"aART" => Some("ALBUMARTIST"), b"\xa9alb" => Some("ALBUM"), b"\xa9day" => Some("DATE"), b"\xa9gen" => Some("GENRE"), b"\xa9cmt" => Some("COMMENT"), _ => None };
                    // в «ключевых» тегах (mdta) коробка названа номером — картинку там узнаём по содержимому
                    let num = depth > 0 && t[0] == 0 && t[1] == 0;
                    if key.is_some() || t == b"trkn" || t == b"disk" || t == b"covr" || t == b"gnre" || num {
                        let t2 = t.to_vec(); let mut had = false;
                        kids(mv, a, z, &mut |dt, da, dz| {
                            if dt != b"data" { return; } had = true;
                            let v = mv.get((da + 8).min(dz)..dz).unwrap_or(&[]);
                            if t2 == b"covr" || (num && art::sniff(v).is_some()) { m.add_pic(3, "", v); }
                            else if t2 == b"trkn" || t2 == b"disk" { if v.len() >= 4 { m.tags.insert(if t2 == b"trkn" { "TRACKNUMBER" } else { "DISCNUMBER" }.into(), u16be(v, 2).to_string()); } }
                            else if let Some(k) = key { if !m.tags.contains_key(k) { m.tags.insert(k.into(), clean(&String::from_utf8_lossy(v))); } }
                        });
                        if t2 == b"covr" && !had { m.add_pic(3, "", mv.get(a..z).unwrap_or(&[])); }   // картинка прямо в covr, без коробки data
                    }
                }
            }
        });
    }
    let mut tr = vec![];
    if let Some(mv) = &moov { walk(mv, 0, mv.len(), &mut m, &mut tr, 0); }
    if m.pic.is_none() { for b in &outer { walk(b, 0, b.len(), &mut m, &mut tr, 0); } }
    if let Some(t) = tr.iter().find(|t| t.sound) {
        m.audio = true; m.ch = t.ch; m.sr = t.sr;
        match &t.entry { b"alac" => { m.codec = "ALAC".into(); m.bits = t.bits; } b"fLaC" => { m.codec = "FLAC".into(); m.bits = t.bits; } b"Opus" => m.codec = "OPUS".into(), _ => {} }
    }
    m.video = tr.iter().any(|t| t.vide && !t.still && t.count > 1);
    if m.pic.is_none() { if let Some(t) = tr.iter().find(|t| t.vide && t.still && t.off > 0 && t.size > 100 && (t.size as usize) < MAX_PIC) { let d = read_at(r, t.off, t.size as usize); m.add_pic(0, "", &d); } }
    if m.dur > 0.0 { m.kbps = ((size * 8) as f64 / m.dur / 1000.0).round() as u32; }
    m
}

/// WAV и RF64: идём по всем частям файла — ID3 с обложкой программы пишут после звука, в самом конце
fn wav_meta(r: &mut dyn Rs, size: u64) -> Option<Meta> {
    let b = read_at(r, 0, 12); if b.len() < 12 || !(&b[0..4] == b"RIFF" || &b[0..4] == b"RF64" || &b[0..4] == b"BW64") || &b[8..12] != b"WAVE" { return None; }
    let mut m = Meta { codec: "WAV".into(), ..Default::default() }; let mut o = 12u64; let (mut rate, mut big, mut guard, mut done) = (0u32, 0u64, 0, false);
    while o + 8 <= size && guard < 4096 {
        guard += 1; let h = read_at(r, o, 8); if h.len() < 8 { break; } let id = &h[0..4]; let mut len = u32le(&h, 4) as u64;
        match id {
            b"ds64" => { let d = read_at(r, o + 8, 24); big = u32le(&d, 8) as u64 | (u32le(&d, 12) as u64) << 32; }
            b"fmt " => { let d = read_at(r, o + 8, 16); m.ch = u16le(&d, 2) as u32; m.sr = u32le(&d, 4); rate = u32le(&d, 8); m.bits = u16le(&d, 14) as u32; }
            b"data" if !done => { done = true; if len == 0xffff_ffff && big > 0 { len = big; } len = len.min(size - o - 8); if rate > 0 { m.dur = len as f64 / rate as f64; } }
            b"id3 " | b"ID3 " => { let mut t = Meta::default(); id3v2(r, o + 8, &mut t); fill(&mut m, t); }
            b"LIST" if len < 1 << 20 => { let d = read_at(r, o + 8, len as usize); if d.starts_with(b"INFO") { let mut t = Meta::default(); let mut p = 4; while p + 8 <= d.len() { let l = u32le(&d, p + 4) as usize; let k = match &d[p..p + 4] { b"INAM" => "TITLE", b"IART" => "ARTIST", b"IPRD" => "ALBUM", b"ICRD" => "DATE", b"IGNR" => "GENRE", b"ITRK" | b"IPRT" => "TRACKNUMBER", _ => "" }; let v = d.get(p + 8..(p + 8 + l).min(d.len())).unwrap_or(&[]); if !k.is_empty() { t.tags.insert(k.into(), clean(&first0(text_auto(v)))); } p += 8 + l + (l & 1); } fill(&mut m, t); } }
            _ => {}
        }
        let Some(n) = o.checked_add(8 + len + (len & 1)) else { break }; o = n;
    }
    if rate > 0 { m.kbps = (rate as f64 * 8.0 / 1000.0).round() as u32; }
    Some(m)
}

fn ext80(b: &[u8], o: usize) -> f64 {
    if o + 10 > b.len() { return 0.0; }
    let e = (((b[o] & 0x7f) as i32) << 8) | b[o + 1] as i32; let hi = u32be(b, o + 2) as f64; let lo = u32be(b, o + 6) as f64;
    if e == 0 && hi == 0.0 && lo == 0.0 { return 0.0; }
    (hi * 2f64.powi(-31) + lo * 2f64.powi(-63)) * 2f64.powi(e - 16383) * if b[o] & 0x80 != 0 { -1.0 } else { 1.0 }
}
/// AIFF: ID3 с обложкой обычно стоит после звука — идём по всем частям
fn aiff_meta(r: &mut dyn Rs, size: u64) -> Option<Meta> {
    let b = read_at(r, 0, 12); if b.len() < 12 || &b[0..4] != b"FORM" || !(&b[8..12] == b"AIFF" || &b[8..12] == b"AIFC") { return None; }
    let mut m = Meta { codec: "AIFF".into(), ..Default::default() }; let mut o = 12u64; let mut guard = 0;
    while o + 8 <= size && guard < 4096 {
        guard += 1; let h = read_at(r, o, 8); if h.len() < 8 { break; } let len = u32be(&h, 4) as u64;
        match &h[0..4] {
            b"COMM" => { let d = read_at(r, o + 8, 18); m.ch = u16be(&d, 0) as u32; let frames = u32be(&d, 2) as f64; m.bits = u16be(&d, 6) as u32; m.sr = ext80(&d, 8).round().clamp(0.0, 1e8) as u32; if m.sr > 0 { m.dur = frames / m.sr as f64; } }
            b"ID3 " | b"id3 " => { let mut t = Meta::default(); id3v2(r, o + 8, &mut t); fill(&mut m, t); }
            b"NAME" | b"AUTH" if len < 4096 => { let d = read_at(r, o + 8, len as usize); let v = clean(&text_auto(&d)); if !v.is_empty() { m.tags.entry(if &h[0..4] == b"NAME" { "TITLE" } else { "ARTIST" }.into()).or_insert(v); } }
            _ => {}
        }
        o += 8 + len + (len & 1);
    }
    Some(m)
}
/// DSDIFF (DFF): части с 64-битной длиной, ID3 — в конце
fn dff_id3(r: &mut dyn Rs, size: u64, m: &mut Meta) {
    let h = read_at(r, 0, 16); if !h.starts_with(b"FRM8") { return; } let mut o = 16u64;
    for _ in 0..256 {
        if o + 12 > size { break; } let h = read_at(r, o, 12); if h.len() < 12 { break; } let len = u64::from_be_bytes(h[4..12].try_into().unwrap());
        if &h[0..4] == b"ID3 " { id3v2(r, o + 12, m); return; }
        let Some(n) = len.checked_add(12 + (len & 1)).and_then(|x| x.checked_add(o)) else { break }; o = n;
    }
}
/// Matroska/WebM: вложения с картинками (cover.jpg, cover_land.png, small_cover.jpg)
fn mkv_pics(r: &mut dyn Rs, size: u64, m: &mut Meta) {
    fn vint(b: &[u8], o: usize, keep: bool) -> Option<(u64, usize)> { let f = *b.get(o)?; if f == 0 { return None; } let n = f.leading_zeros() as usize + 1; let mut v = if keep { f as u64 } else { f as u64 & ((1u64 << (8 - n)) - 1) }; for i in 1..n { v = v << 8 | *b.get(o + i)? as u64; } if !keep && v == (1u64 << (7 * n)) - 1 { v = u64::MAX; } Some((v, n)) }
    let el = |b: &[u8], o: usize| -> Option<(u64, u64, usize)> { let (id, a) = vint(b, o, true)?; let (l, c) = vint(b, o + a, false)?; Some((id, l, a + c)) };
    let mut o = 0u64; let mut deep = false;
    for _ in 0..200_000 {
        if o >= size { break; } let h = read_at(r, o, 12); let Some((id, len, hl)) = el(&h, 0) else { break };
        if id == 0x18538067 && !deep { deep = true; o += hl as u64; continue; }
        if id == 0x1941a469 && len < MAX_PIC as u64 {
            let b = read_at(r, o + hl as u64, len as usize); let mut p = 0;
            while let Some((id, l, hl)) = el(&b, p) {
                let e = (p + hl).saturating_add(l as usize).min(b.len());
                if id == 0x61a7 { let (mut q, mut name, mut data) = (p + hl, String::new(), None); while let Some((i2, l2, h2)) = el(&b[..e], q) { let z = (q + h2).saturating_add(l2 as usize).min(e); if i2 == 0x466e { name = String::from_utf8_lossy(&b[q + h2..z]).to_string(); } if i2 == 0x465c { data = Some((q + h2, z)); } if z <= q { break; } q = z; } if let Some((x, y)) = data { let small = name.to_lowercase().starts_with("small"); m.add_pic(if small { 1 } else if name.to_lowercase().starts_with("cover") { 3 } else { 0 }, &name, &b[x..y]); } }
                if e <= p { break; } p = e;
            }
        }
        if len == u64::MAX { break; } let Some(n) = o.checked_add(hl as u64 + len) else { break }; o = n;
    }
}

// APE и WavPack: формат и длительность из заголовков, теги — APEv2 в конце файла (или ID3v1)
fn ape_tags(r: &mut dyn Rs, size: u64, m: &mut Meta) {
    let mut end = size;
    let t1 = read_at(r, size.saturating_sub(128), 128); let v1 = t1.len() == 128 && t1.starts_with(b"TAG");
    if v1 { end -= 128; }
    if !ape_v2(r, end, m) && v1 { let g = |a: usize, b: usize| clean(&cp1251(&t1[a..b])); m.tags.insert("TITLE".into(), g(3, 33)); m.tags.insert("ARTIST".into(), g(33, 63)); m.tags.insert("ALBUM".into(), g(63, 93)); m.tags.insert("DATE".into(), g(93, 97)); if t1[125] == 0 && t1[126] != 0 { m.tags.insert("TRACKNUMBER".into(), t1[126].to_string()); } }
}
/// тег APEv2, который кончается в end; → нашёлся ли
fn ape_v2(r: &mut dyn Rs, end: u64, m: &mut Meta) -> bool {
    let mut end = end; let mut f = read_at(r, end.saturating_sub(32), 32);
    if f.len() == 32 && &f[23..32] == b"LYRICS200" { let n = latin(&f[17..23]).parse::<u64>().unwrap_or(0) + 15; end = end.saturating_sub(n); f = read_at(r, end.saturating_sub(32), 32); }   // между тегом и концом — тексты Lyrics3
    if f.len() < 32 || &f[0..8] != b"APETAGEX" { return false; }
    let tsize = u32le(&f, 12) as u64; let items = u32le(&f, 16);
    if tsize <= 32 || tsize > MAX_PIC as u64 || tsize > end { return false; }
    let b = read_at(r, end - tsize, (tsize - 32) as usize); let mut o = 0usize;
    for _ in 0..items.min(10_000) {
        if o + 9 >= b.len() { break; }
        let len = u32le(&b, o) as usize; let fl = u32le(&b, o + 4); let Some(z) = b[o + 8..].iter().position(|&c| c == 0).map(|x| x + o + 8) else { break };
        if z + 1 + len > b.len() { break; }
        let key = latin(&b[o + 8..z]).to_uppercase(); let v = &b[z + 1..z + 1 + len]; o = z + 1 + len;
        let kind = (fl >> 1) & 3;
        if kind == 1 && (key.contains("COVER") || key.contains("PICTURE") || key.contains("ARTWORK") || key.contains("ALBUM ART")) {
            // «имя файла» и ноль, потом картинка; бывает и без имени
            let (name, data) = if art::sniff(v).is_some() { (String::new(), v) } else { v.iter().take(1024).position(|&c| c == 0).map(|i| (latin(&v[..i]), &v[i + 1..])).unwrap_or((String::new(), v)) };
            if key == "METADATA_BLOCK_PICTURE" { add_block(m, v); } else { m.add_pic(if key.contains("FRONT") { 3 } else if key.contains("BACK") { 4 } else if key.contains("ICON") { 1 } else if key.contains("MEDIA") || key.contains("LEAFLET") { 6 } else if key.contains("ARTIST") || key.contains("BAND") { 8 } else { 0 }, &name, data); }
            continue;
        }
        if kind != 0 { continue; }
        let k = match key.as_str() { "YEAR" => "DATE".to_string(), "TRACK" => "TRACKNUMBER".into(), "DISC" => "DISCNUMBER".into(), "ALBUM ARTIST" => "ALBUMARTIST".into(), "PUBLISHER" => "ORGANIZATION".into(), "CATALOG" => "CATALOGNUMBER".into(), k => k.split_whitespace().collect::<String>() };
        let val = if k == "CUESHEET" { String::from_utf8_lossy(v).to_string() } else { clean(&first0(String::from_utf8_lossy(v).to_string())) };
        m.tags.insert(k, val);
    }
    true
}
/// заголовок APE (Monkey's Audio, версии ≥ 3.98) → частота, каналы, разрядность, длительность
fn ape_head(r: &mut dyn Rs) -> Option<(u32, u32, u32, f64)> {
    let b = read_at(r, 0, 128); if !b.starts_with(b"MAC ") { return None; }
    let ver = u16le(&b, 4);
    if ver >= 3980 {
        let d = u32le(&b, 8) as usize; let h = &b[d.min(b.len())..];
        if h.len() < 24 { return None; }
        let bpf = u32le(h, 4) as f64; let flb = u32le(h, 8) as f64; let tf = u32le(h, 12) as f64; let bits = u16le(h, 16) as u32; let ch = u16le(h, 18) as u32; let sr = u32le(h, 20);
        let frames = if tf > 0.0 { (tf - 1.0) * bpf + flb } else { 0.0 };
        return Some((sr, ch, bits, if sr > 0 { frames / sr as f64 } else { 0.0 }));
    }
    // старые версии: заголовок сразу после «MAC »
    let comp = u16le(&b, 6); let flags = u16le(&b, 8); let ch = u16le(&b, 10) as u32; let sr = u32le(&b, 12); let tf = u32le(&b, 24) as f64; let flb = u32le(&b, 28) as f64;
    let bpf = if ver >= 3950 { 73728.0 * 4.0 } else if ver >= 3900 || (ver >= 3800 && comp == 4000) { 73728.0 } else { 9216.0 };
    let bits = if flags & 1 != 0 { 8 } else if flags & 8 != 0 { 24 } else { 16 };
    let frames = if tf > 0.0 { (tf - 1.0) * bpf + flb } else { 0.0 };
    Some((sr, ch, bits, if sr > 0 { frames / sr as f64 } else { 0.0 }))
}
/// заголовок WavPack (блок wvpk) → частота, каналы, разрядность, длительность
fn wv_head(r: &mut dyn Rs) -> Option<(u32, u32, u32, f64)> {
    let b = read_at(r, 0, 32); if !b.starts_with(b"wvpk") || b.len() < 32 { return None; }
    let total = u32le(&b, 12); let flags = u32le(&b, 24);
    const RATES: [u32; 15] = [6000, 8000, 9600, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 64000, 88200, 96000, 192000];
    let ri = ((flags >> 23) & 0xf) as usize; let sr = if ri < 15 { RATES[ri] } else { 44100 };
    let bits = ((flags & 3) + 1) * 8; let ch = if flags & 4 != 0 { 1 } else { 2 };
    Some((sr, ch, bits, if total != u32::MAX && sr > 0 { total as f64 / sr as f64 } else { 0.0 }))
}

/// Теги и сведения о файле (как readMeta в local.js). r — поток файла (обычного или куска образа).
pub fn read_meta(r: &mut dyn Rs, size: u64, ext: &str) -> Meta {
    let m = match ext {
        "flac" => flac_meta(r, size),
        "mp3" => Some(mp3_meta(r, size)),
        "wav" => wav_meta(r, size),
        "ogg" | "oga" | "opus" => Some(ogg_meta(r, size, ext == "opus")),
        "m4a" | "m4b" | "mp4" => Some(mp4_meta(r, size)),
        "aif" | "aiff" | "aifc" => aiff_meta(r, size),
        "aac" => { let mut m = Meta { codec: "AAC".into(), ..Default::default() }; id3v2(r, 0, &mut m); let mut t = Meta::default(); if ape_v2(r, size, &mut t) { fill(&mut m, t); } Some(m) }
        "webm" | "weba" => { let mut m = Meta { codec: "WEBM".into(), ..Default::default() }; mkv_pics(r, size, &mut m); Some(m) }
        "ape" | "wv" => {
            let h = if ext == "ape" { ape_head(r) } else { wv_head(r) };
            let mut m = Meta { codec: if ext == "ape" { "APE" } else { "WavPack" }.into(), ..Default::default() };
            if let Some((sr, ch, bits, dur)) = h { m.sr = sr; m.ch = ch; m.bits = bits; m.dur = dur; if dur > 0.0 { m.kbps = ((size * 8) as f64 / dur / 1000.0).round() as u32; } }
            ape_tags(r, size, &mut m); let mut t = Meta::default(); if m.pic.is_none() && id3v2(r, 0, &mut t) > 0 { fill(&mut m, t); }   // у части APE впереди стоит ID3
            Some(m)
        }
        _ => None,
    };
    m.unwrap_or_else(|| Meta { codec: audio_codec(ext).unwrap_or("").to_string(), ..Default::default() })
}

// ——— «WAV для CD» и запись диска: отдельные файлы, не из библиотеки (перенос adhocOne / folderAudio из local.js) ———
/// сведения об отдельном файле для окна: { id: "cdw:x…", file: "x…", title, artist, album, n, dur, fmt, size, name, path }
/// или { err, name, path }. Номер файла (file) — как у Electron: «x» + отпечаток пути.
pub fn adhoc_one(p: &str) -> Value {
    let name = base(p).to_string();
    let ext = ext_of(p);
    let bad = |e: &str| json!({ "err": e, "name": name, "path": p });
    if ext == "wma" { return bad("формат WMA не поддерживается — сохраните файл в FLAC или WAV другой программой"); }
    let Ok(md) = std::fs::metadata(p) else { return bad("файл не найден или недоступен") };
    if !md.is_file() || md.len() == 0 { return bad("файл пустой"); }
    let Ok(mut f) = File::open(p) else { return bad("не удалось прочитать файл: нет доступа") };
    let m = read_meta(&mut f, md.len(), &ext);
    let t = |k: &str| m.tags.get(k).cloned().unwrap_or_default();
    let title = { let x = t("TITLE"); if !x.is_empty() { x } else { strip_num(&stem(p)) } };
    let artist = { let a = t("ARTIST"); if !a.is_empty() { a } else { t("ALBUMARTIST") } };
    let codec = if m.codec.is_empty() { ext.to_uppercase() } else { m.codec.clone() };
    let id = format!("x{}", fid(p));
    json!({ "id": format!("cdw:{id}"), "file": id, "title": title, "artist": artist, "album": t("ALBUM"), "n": num(&t("TRACKNUMBER")), "dur": m.dur.max(0.0),
        "fmt": { "codec": codec, "sr": m.sr, "bits": m.bits, "ch": m.ch, "kbps": m.kbps, "vbr": m.vbr }, "size": md.len(), "name": name, "path": p })
}
/// «01 - Название» → «Название» (номер в начале имени файла)
fn strip_num(s: &str) -> String {
    let b = s.as_bytes();
    let d = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if (1..=3).contains(&d) {
        let sep = b[d..].iter().take_while(|c| matches!(c, b' ' | b'.' | b'-' | b'_' | b'\t')).count();
        if sep > 0 && d + sep < b.len() { return s[d + sep..].to_string(); }
    }
    s.to_string()
}
/// все звуковые файлы папки (с вложенными), по порядку имён: «2 …» раньше «10 …»
pub fn folder_audio(root: &str) -> Vec<String> {
    let mut all = Vec::new();
    walk(root, &mut all, 0);
    let mut out: Vec<String> = all.into_iter().map(|e| e.p).filter(|p| { let e = ext_of(p); audio_codec(&e).is_some() || matches!(e.as_str(), "aif" | "aiff" | "aifc") }).collect();
    out.sort_by(|a, b| natural_cmp(&a.to_lowercase(), &b.to_lowercase()));
    out.dedup();
    out
}

// ——— CUE ———
#[derive(Debug, Clone, Default)]
pub struct CueTrack { pub n: u32, pub tags: BTreeMap<String, String>, pub start: f64 }
#[derive(Debug, Clone, Default)]
pub struct CueFile { pub name: String, pub kind: String, pub tracks: Vec<CueTrack>, pub resolved: Option<String> }
#[derive(Debug, Clone, Default)]
pub struct Cue { pub tags: BTreeMap<String, String>, pub files: Vec<CueFile> }

pub fn parse_cue(text: &str) -> Cue {
    let mut cue = Cue::default();
    struct T { n: u32, ty: String, tags: BTreeMap<String, String>, start: Option<f64>, pre: Option<f64> }
    let mut files: Vec<(String, String, Vec<T>)> = vec![];
    let val = |s: &str| -> String { let s = s.trim(); if let Some(r) = s.strip_prefix('"') { match r.rfind('"') { Some(i) => r[..i].to_string(), None => r.to_string() } } else { s.to_string() } };
    let mut in_track = false;
    for raw in text.lines() {
        let line = raw.trim(); if line.is_empty() { continue; }
        let (cmd, rest) = match line.find(' ') { Some(i) => (line[..i].to_uppercase(), &line[i + 1..]), None => (line.to_uppercase(), "") };
        match cmd.as_str() {
            "FILE" => {
                let r = rest.trim();
                let (name, kind) = if let Some(q) = r.strip_prefix('"') { match q.rfind('"') { Some(i) => (q[..i].to_string(), q[i + 1..].trim().to_uppercase()), None => (q.to_string(), String::new()) } } else { let mut it = r.split_whitespace(); (it.next().unwrap_or("").to_string(), it.next().unwrap_or("").to_uppercase()) };
                files.push((name, kind, vec![])); in_track = false;
            }
            "TRACK" => {
                let Some(f) = files.last_mut() else { continue };
                let mut it = rest.split_whitespace(); let n = it.next().and_then(|x| x.parse().ok()).unwrap_or(f.2.len() as u32 + 1); let ty = it.next().unwrap_or("AUDIO").to_uppercase();
                f.2.push(T { n, ty, tags: BTreeMap::new(), start: None, pre: None }); in_track = true;
            }
            "INDEX" if in_track => {
                let mut it = rest.split_whitespace(); let no: u32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(1);
                let mm: Vec<f64> = it.next().unwrap_or("").split(':').filter_map(|x| x.parse().ok()).collect();
                if mm.len() == 3 { let s = mm[0] * 60.0 + mm[1] + mm[2] / 75.0; if let Some(t) = files.last_mut().and_then(|f| f.2.last_mut()) { if no == 1 { t.start = Some(s); } else if no == 0 { t.pre = Some(s); } } }
            }
            "TITLE" | "PERFORMER" | "SONGWRITER" | "ISRC" => {
                let v = val(rest);
                match files.last_mut().and_then(|f| f.2.last_mut()).filter(|_| in_track) { Some(t) => { t.tags.insert(cmd.clone(), v); } None => { cue.tags.insert(cmd.clone(), v); } }
            }
            "REM" => {
                if let Some(i) = rest.find(' ') { let k = rest[..i].to_uppercase(); let v = val(&rest[i + 1..]);
                    match files.last_mut().and_then(|f| f.2.last_mut()).filter(|_| in_track) { Some(t) => { t.tags.insert(k, v); } None => { cue.tags.insert(k, v); } } }
            }
            "CATALOG" => { cue.tags.insert("CATALOG".into(), rest.trim().to_string()); }
            _ => {}
        }
    }
    for (name, kind, ts) in files {
        let tracks = ts.into_iter().filter(|t| (t.start.is_some() || t.pre.is_some()) && t.ty == "AUDIO").map(|t| CueTrack { n: t.n, tags: t.tags, start: t.start.or(t.pre).unwrap_or(0.0) }).collect();
        cue.files.push(CueFile { name, kind, tracks, resolved: None });
    }
    cue
}

// ——— ISO 9660 / Joliet ———
pub struct IsoItem { pub rel: String, pub off: u64, pub size: u64 }
pub fn iso_list(p: &Path) -> Result<Vec<IsoItem>, String> {
    let mut f = File::open(p).map_err(|e| e.to_string())?; let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let (mut root, mut joliet) = (None::<Vec<u8>>, false);
    for s in 16..64u64 {
        let d = read_at(&mut f, s * 2048, 2048); if d.len() < 2048 || &d[1..6] != b"CD001" { break; }
        let t = d[0]; if t == 255 { break; }
        if t == 1 && root.is_none() { root = Some(d[156..190].to_vec()); }
        if t == 2 && d[88] == 0x25 && d[89] == 0x2f && [0x40, 0x43, 0x45].contains(&d[90]) { root = Some(d[156..190].to_vec()); joliet = true; }
    }
    let Some(root) = root else { let sa = read_at(&mut f, 510 * 2048, 8); return Err(if sa == b"SACDMTOC" { "образ SACD пока не поддерживается".into() } else { "нет ISO 9660".into() }); };
    let mut items = Vec::new(); let mut guard = 0usize;
    fn dir(f: &mut File, len: u64, lba: u64, sz: u64, rel: &str, depth: u32, joliet: bool, guard: &mut usize, items: &mut Vec<IsoItem>) {
        if depth > 12 || *guard > 20000 { return; }
        let d = read_at(f, lba * 2048, sz.min(8 << 20) as usize); let mut o = 0usize;
        while o < d.len() && *guard < 20000 {
            *guard += 1;
            let rl = d[o] as usize; if rl == 0 { o = (o / 2048 + 1) * 2048; continue; }
            if o + 33 > d.len() { break; }
            let ext = u32le(&d, o + 2) as u64; let size = u32le(&d, o + 10) as u64; let fl = d[o + 25]; let nl = d[o + 32] as usize;
            let nb = d.get(o + 33..o + 33 + nl).unwrap_or(&[]);
            if !(nl == 1 && !nb.is_empty() && (nb[0] == 0 || nb[0] == 1)) {
                let mut n = if joliet { utf16(nb, false) } else { latin(nb) };
                if let Some(i) = n.rfind(';') { if n[i + 1..].chars().all(|c| c.is_ascii_digit()) { n.truncate(i); } }
                if n.ends_with('.') { n.pop(); }
                let r2 = format!("{rel}/{n}");
                if fl & 2 != 0 { dir(f, len, ext, size, &r2, depth + 1, joliet, guard, items); }
                else if ext * 2048 + size <= len { items.push(IsoItem { rel: r2, off: ext * 2048, size }); }
            }
            o += rl;
        }
    }
    dir(&mut f, len, u32le(&root, 2) as u64, u32le(&root, 10) as u64, "", 0, joliet, &mut guard, &mut items);
    Ok(items)
}

/// естественный порядок: «2» раньше «10»
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase()); let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal, (None, _) => return std::cmp::Ordering::Less, (_, None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut n1 = String::new(); while let Some(&c) = x.peek() { if c.is_ascii_digit() { n1.push(c); x.next(); } else { break; } }
                let mut n2 = String::new(); while let Some(&d) = y.peek() { if d.is_ascii_digit() { n2.push(d); y.next(); } else { break; } }
                let o = n1.trim_start_matches('0').len().cmp(&n2.trim_start_matches('0').len()).then(n1.trim_start_matches('0').cmp(n2.trim_start_matches('0')));
                if o != std::cmp::Ordering::Equal { return o; }
            }
            (Some(c), Some(d)) => { if c != d { return c.cmp(&d); } x.next(); y.next(); }
        }
    }
}
// ——— обложка из папки ———
fn is_sub(name: &str) -> bool {
    let l = name.to_lowercase();
    ["art", "arts", "image", "images", "img", "pic", "pics", "pictures", "booklet", "front"].contains(&l.as_str()) || ["scan", "cover", "artwork", "booklet", "обложк", "скан", "буклет"].iter().any(|w| l.starts_with(w)) || l.ends_with("scans") || l.ends_with("covers") || l.ends_with("artwork")
}
/// «CD1», «Disc 2», «CD 1 - Название», «Диск 3»
fn is_cd_dir(name: &str) -> bool {
    let l = name.to_lowercase();
    ["cd", "disc", "disk", "dvd", "диск", "vinyl", "lp"].iter().any(|p| l.strip_prefix(p).map(|r| { let r = r.trim_start_matches([' ', '-', '_', '.', '#', '№']); let n = r.chars().take_while(|c| c.is_ascii_digit()).count(); (1..=2).contains(&n) && !r[n..].chars().next().map(|c| c.is_alphanumeric()).unwrap_or(false) }).unwrap_or(false))
}
/// папка внутри альбома, названная форматом: «FLAC», «MP3 320», «24-96»
fn is_fmt_dir(name: &str) -> bool { let l = name.to_lowercase(); ["flac", "mp3", "wav", "ape", "alac", "aac", "m4a", "lossless", "lossy", "hi-res", "hires", "audio", "music", "tracks", "треки", "музыка", "16bit", "24bit", "16-", "24-"].iter().any(|p| l.starts_with(p)) }

/// Имя картинки → очередь (меньше — лучше): 0–2,9 — обложка по имени, 3–5 — просто картинка в папке альбома, 6 и дальше — не лицевая.
fn name_rank(p: &str, i: usize, names: &[String]) -> f64 {
    let b = stem(base(p).trim_start_matches('.')).to_lowercase(); let nb = norm(&b);
    // название альбома само бывает с «back» или «side» («Back in Black.jpg») — смотрим на то, что останется без него
    let mut rest = b.clone(); for n in names { if n.chars().count() > 2 { rest = rest.replace(n.as_str(), " "); } }
    let exact = !nb.is_empty() && names.iter().any(|n| norm(n) == nb);
    if exact { return 0.4; }
    if is_front(&rest) { return if is_rear(&rest) { 2.0 } else { 0.0 }; }   // «front-back» — разворот
    if is_back(&rest) { return 7.0; }
    if ["spectr", "спектр", "waveform", "aucdtect", "foo_dr", "dr14", "screenshot", "скриншот", "logo", "banner", "fanart", "backdrop", "artist", "poster", "icon"].iter().any(|w| rest.contains(w)) { return 6.0; }
    let small = ["thumb", "small", "mini", "preview"].iter().any(|w| rest.contains(w));
    if small { return if rest.starts_with("thumb") || rest.contains("cover") || rest.contains("folder") || rest.starts_with("albumart") { 1.6 } else { 5.0 }; }
    if ["cover", "folder", "обложка"].iter().any(|w| rest.trim_start().starts_with(w)) || art::has_word(&rest, "cover") { return 0.0; }
    if ["albumart", "album", "art"].iter().any(|w| rest.trim_start().starts_with(w)) { return 1.0; }
    if names.iter().any(|n| { let n = norm(n); n.chars().count() >= 4 && nb.contains(&n) }) { return 0.8; }
    3.0 + (i as f64 * 0.05).min(0.9)
}
#[derive(Clone, Default, Debug)]
struct Found { named: String, linked: String, other: String, last: String, back: String }
type Keep = std::cell::RefCell<Map<String, Value>>;
/// Поиск картинок рядом с музыкой. Каждая папка смотрится один раз, каждая картинка открывается один раз — и только если дошла очередь;
/// размеры и ссылки запоминаются до изменения файла.
struct Finder<'a> { img_dir: HashMap<String, Vec<String>>, subs: HashMap<String, Vec<String>>, info: HashMap<String, (f64, u64)>, sides: HashMap<String, Vec<(String, f64, u64)>>, audio_dirs: HashMap<String, usize>, kids: HashMap<String, usize>, old: Map<String, Value>, keep: Keep, old_sides: Map<String, Value>, keep_sides: Keep, cov_dir: &'a Path }
impl Finder<'_> {
    /// цела ли картинка и какого размера (0 — не записан)
    fn size(&self, p: &str) -> Option<(u32, u32)> {
        let read = |v: &Value| if v["k"].as_u64() == Some(1) { Some((v["w"].as_u64().unwrap_or(0) as u32, v["h"].as_u64().unwrap_or(0) as u32)) } else { None };
        if let Some(v) = self.keep.borrow().get(p) { return read(v); }
        let (m, s) = self.info.get(p).copied().or_else(|| std::fs::metadata(p).ok().map(|x| (mtime_ms(&x), x.len()))).unwrap_or((0.0, 0));
        let v = match self.old.get(p) { Some(o) if o["m"].as_f64() == Some(m) && o["s"].as_u64() == Some(s) => o.clone(), _ => match art::probe_file(Path::new(p)).filter(|i| i.kind.usable()) { Some(i) => json!({ "m": m, "s": s, "k": 1, "w": i.w, "h": i.h, "web": i.kind.web() }), None => json!({ "m": m, "s": s, "k": 0 }) } };
        let r = read(&v); self.keep.borrow_mut().insert(p.to_string(), v); r
    }
    fn web(&self, p: &str) -> bool { self.size(p); self.keep.borrow().get(p).map(|v| v["web"].as_bool() != Some(false)).unwrap_or(true) }
    /// ссылки из текстов папки → (файл, речь об обороте)
    fn links(&self, d: &str) -> Vec<(String, bool)> {
        let mut out = vec![];
        for (p, m, s) in self.sides.get(d).map(|v| v.as_slice()).unwrap_or(&[]) {
            let v = match self.old_sides.get(p) { Some(o) if o["m"].as_f64() == Some(*m) && o["s"].as_u64() == Some(*s) => o.clone(), _ => {
                let t = std::fs::read(p).map(|b| text_auto(&b)).unwrap_or_default();
                let r: Vec<Value> = art::refs(&t).into_iter().filter_map(|r| match r {
                    art::Ref::File(n, b) => Some(json!({ "n": n, "b": b })),
                    art::Ref::Data(d, b) => art::clean(&d).filter(|x| x.1.kind.usable()).map(|(d, i)| json!({ "f": save_pic(&d, i.kind.ext(), self.cov_dir), "b": b })),
                }).collect();
                json!({ "m": m, "s": s, "r": r })
            } };
            for r in v["r"].as_array().into_iter().flatten() {
                let b = r["b"].as_bool().unwrap_or(false);
                if let Some(f) = r["f"].as_str() { if self.size(f).is_some() { out.push((f.to_string(), b)); } continue; }
                for n in r["n"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
                    // чужой полный путь («D:\\Rip\\cover.jpg») указывает на компьютер того, кто делал рип, — ищем файл с этим именем здесь
                    let abs = n.starts_with(['/', '\\']) || n.as_bytes().get(1) == Some(&b':'); let n = sep_fix(if abs { base(n) } else { n.trim_start_matches("./").trim_start_matches(".\\") });
                    if n.is_empty() || n.split(SEP).filter(|x| *x == "..").count() > 1 { continue; }
                    let f = join(d, &n); if Path::new(&f).is_file() && self.size(&f).is_some() { out.push((f, b)); break; }
                }
            }
            self.keep_sides.borrow_mut().insert(p.clone(), v);
        }
        out
    }
    /// d — папка трека; names — как альбом может называться (в нижнем регистре); mixed — в папке свалены разные альбомы
    fn find(&self, d: &str, names: &[String], mixed: bool) -> Found {
        let up = dirname(d); let cd = is_cd_dir(base(d)); let mut c: Vec<(f64, String)> = vec![]; let mut rear: Vec<(f64, String)> = vec![];
        let mut add = |dir: &str, extra: f64, max: f64| { let Some(l) = self.img_dir.get(dir) else { return }; let mut l = l.clone(); l.sort_by(|a, b| natural_cmp(a, b)); for (i, p) in l.into_iter().enumerate() { let r = name_rank(&p, i, names); if r == 7.0 && is_rear(&stem(base(&p)).to_lowercase()) { rear.push((extra, p.clone())); } if r <= max { c.push((r + extra, p)); } } };
        let any = if mixed { 1.0 } else { 9.0 };
        add(d, 0.0, any); for s in self.subs.get(d).into_iter().flatten() { add(s, 2.0, any); }
        if cd { add(&up, 1.0, any); for s in self.subs.get(&up).into_iter().flatten() { add(s, 2.2, any); } }
        // музыка лежит в подпапке «FLAC» или единственной подпапке, а обложка — над ней
        else if !self.audio_dirs.contains_key(&up) && (is_fmt_dir(base(d)) || self.kids.get(&up) == Some(&1)) { add(&up, 1.2, 1.0); if is_fmt_dir(base(d)) { for s in self.subs.get(&up).into_iter().flatten() { add(s, 2.2, 1.0); } } }
        c.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut f = Found::default(); let area = |x: (u32, u32)| x.0 as u64 * x.1 as u64;
        // по имени: первая целая; среди равных — заметно более крупная; совсем мелкие — после остальных
        let mut best: Option<(f64, u64, String)> = None;
        for (r, p) in c.iter().filter(|x| x.0 < 3.0) {
            if let Some(b) = &best { if *r > b.0 && b.1 >= (SMALL * SMALL) as u64 { break; } }
            let Some(z) = self.size(p) else { continue }; let a = if z.0 == 0 { 1_000_000 } else { area(z) };
            if best.as_ref().map(|b| if *r == b.0 { a > b.1 + b.1 / 2 } else { b.1 < (SMALL * SMALL) as u64 && a > b.1 * 2 }).unwrap_or(true) { best = Some((*r, a, p.clone())); }
        }
        if let Some(b) = best { f.named = b.2; }
        for (p, b) in self.links(d).into_iter().chain(if cd { self.links(&up) } else { vec![] }) { if b || is_rear(&stem(base(&p)).to_lowercase()) { if f.back.is_empty() { f.back = p; } } else if f.linked.is_empty() { f.linked = p; } }
        // просто картинки: похожая на обложку — квадратная; развороты буклета — позже
        if f.named.is_empty() { let mut o: Vec<(f64, &String)> = c.iter().filter(|x| x.0 >= 3.0 && x.0 < 6.0).take(12).filter_map(|(r, p)| { let (w, h) = self.size(p)?; let k = w.max(1) as f64 / h.max(1) as f64; Some((r + if w > 0 && w.min(h) < SMALL { 3.0 } else if (0.8..=1.25).contains(&k) { 0.0 } else if k > 1.6 || k < 0.5 { 1.5 } else { 0.5 }, p)) }).collect(); o.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)); if let Some(x) = o.first() { f.other = x.1.clone(); } }
        if let Some(x) = c.iter().filter(|x| x.0 >= 6.0).take(6).find(|x| self.size(&x.1).is_some()) { f.last = x.1.clone(); }
        rear.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)); if let Some(x) = rear.iter().find(|x| self.size(&x.1).is_some()) { f.back = x.1.clone(); }
        f
    }
    /// картинка с именем самого трека («Песня.mp3» → «Песня.jpg»)
    fn own(&self, file: &str) -> Option<String> { let s = stem(file).to_lowercase(); if s.chars().filter(|c| c.is_alphabetic()).count() < 3 { return None; }   // «01.mp3» и «01.jpg» — совпадение номеров, а не связь
        self.img_dir.get(&dirname(file))?.iter().find(|p| stem(p).to_lowercase() == s && self.size(p).is_some()).cloned() }
}
/// Какую картинку показать. Порядок: 1) лицевая из самого файла; 2) картинка с именем трека, затем cover/folder/front… в папке
/// (и в Scans, и над «CD1»); 3) ссылка в .nfo/.cue/.m3u/.xml/.json; 4) остальные картинки альбома. Оборот, буклет, диск, значок —
/// только когда нет ничего другого (→ true: у соседей по альбому может найтись настоящая).
/// Значок меньше 200 точек из файла уступает картинке, которая крупнее его в полтора раза.
fn choose(m: &Value, own: Option<String>, f: &Found, fi: &Finder) -> (String, bool) {
    let cov = m["cov"].as_str().unwrap_or(""); let r = if cov.is_empty() { 99.0 } else { art::rank(m["covType"].as_u64().unwrap_or(0) as u32) }; let min = m["covW"].as_u64().unwrap_or(0).min(m["covH"].as_u64().unwrap_or(0)) as u32;
    let front = r < 2.0; if front && (min == 0 || min >= SMALL) { return (cov.into(), false); }
    let near = [own.unwrap_or_default(), f.named.clone(), f.linked.clone()];
    if let Some(p) = near.iter().find(|p| !p.is_empty() && (!front || fi.size(p).map(|(w, h)| w == 0 || w.min(h) * 2 > min * 3).unwrap_or(false))) { return (p.clone(), false); }
    if r < 5.0 { return (cov.into(), !front); }
    if !f.other.is_empty() { return (f.other.clone(), false); }
    (if cov.is_empty() { f.last.clone() } else { cov.into() }, true)
}
/// Картинки рядом с файлом, который добавили отдельно, без папки. Берём только похожие на обложку: по имени, как у самого
/// файла, или если картинок рядом не больше двух — иначе в «Загрузках» обложкой стало бы случайное фото.
fn side_images(file: &str) -> Vec<Ent> {
    let d = dirname(file); let own = stem(base(file)).to_lowercase(); let mut out = vec![];
    let list = |dir: &str| -> (Vec<Ent>, Vec<String>) {
        let (mut im, mut subs) = (vec![], vec![]);
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten().take(20_000) {
            let n = e.file_name().to_string_lossy().to_string(); if n.starts_with('.') && !hidden_ok(&n) { continue; }
            let Ok(ft) = e.file_type() else { continue }; let p = join(dir, &n);
            if ft.is_dir() { if is_sub(&n) { subs.push(p); } } else if is_img(&n) { if let Ok(md) = e.metadata() { im.push(Ent { p, m: mtime_ms(&md), s: md.len(), vd: None }); } }
        }
        (im, subs)
    };
    let like = |p: &str| -> bool {
        let b = stem(base(p).trim_start_matches('.')).to_lowercase();
        b == own || is_rear(&b) || (!is_back(&b) && (is_front(&b) || b.contains("обложк") || ["cover", "folder", "albumart", "album", "art", "thumb"].iter().any(|w| b.starts_with(w)) || art::has_word(&b, "cover")))
    };
    let (here, subs) = list(&d); let few = here.len() <= 2;
    out.extend(here.into_iter().filter(|x| few || like(&x.p)));
    for s in subs { out.extend(list(&s).0); }
    if is_cd_dir(base(&d)) { let (up, _) = list(&dirname(&d)); let few = up.len() <= 2; out.extend(up.into_iter().filter(|x| few || like(&x.p))); }
    out
}
// ——— библиотека ———
#[derive(Default)]
pub struct Lib { pub v: Value }   // тот же JSON, что у Electron: roots, cache, thumbs, hidden, isoc, tracks, files, covers, vfs
pub struct Ctx<'a> {
    pub cov_dir: PathBuf,
    pub progress: &'a mut dyn FnMut(usize, usize, &str),
    pub thumb: &'a dyn Fn(&Path, &Path) -> bool,   // уменьшенная копия обложки (400 точек): (из, в) → получилось
    pub log: &'a dyn Fn(String),
}

fn mtime_ms(md: &std::fs::Metadata) -> f64 { md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as f64 * 1e3 + d.subsec_nanos() as f64 / 1e6).unwrap_or(0.0) }

pub struct Ent { pub p: String, pub m: f64, pub s: u64, pub vd: Option<String> }
pub fn walk(root: &str, out: &mut Vec<Ent>, depth: usize) {
    if out.len() >= MAX_FILES || depth > MAX_DEPTH { return; }
    let Ok(md) = std::fs::metadata(root) else { return };
    if md.is_file() { out.push(Ent { p: root.to_string(), m: mtime_ms(&md), s: md.len(), vd: None }); return; }
    if !md.is_dir() { return; }
    let Ok(rd) = std::fs::read_dir(root) else { return };
    let mut ents: Vec<_> = rd.flatten().collect(); ents.sort_by_key(|e| e.file_name());
    for e in ents {
        let name = e.file_name().to_string_lossy().to_string();
        if (name.starts_with('.') && !hidden_ok(&name)) || name == "$RECYCLE.BIN" || name == "System Volume Information" { continue; }
        let p = join(root, &name); let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() { walk(&p, out, depth + 1); }
        else if ft.is_file() {
            let ext = ext_of(&name);
            if audio_codec(&ext).is_some() || ext == "cue" || is_img(&name) || is_side(&name) || ext == "iso" || ext == "bin" || ext == "img" {
                if let Ok(md) = e.metadata() { if ext != "cue" && is_side(&name) && md.len() > 4 << 20 { continue; } out.push(Ent { p, m: mtime_ms(&md), s: md.len(), vd: None }); }
            }
        }
        if out.len() >= MAX_FILES { return; }
    }
}

/// Открыть файл библиотеки (обычный или кусок образа) для чтения.
pub fn open_r(p: &str, vfs: &Map<String, Value>) -> Option<(Box<dyn Rs>, u64)> {
    match vfs.get(p) {
        None => { let f = File::open(p).ok()?; let n = f.metadata().ok()?.len(); let b: Box<dyn Rs> = Box::new(f); Some((b, n)) }
        Some(v) => {
            let src = v["src"].as_str()?; let off = v["off"].as_u64()?; let size = v["size"].as_u64()?;
            let f = File::open(src).ok()?;
            if v["wav"].as_bool().unwrap_or(false) { return None; }
            let b: Box<dyn Rs> = Box::new(Slice { f, off, size, pos: 0 }); Some((b, size))
        }
    }
}
struct Slice { f: File, off: u64, size: u64, pos: u64 }
impl Read for Slice { fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { if self.pos >= self.size { return Ok(0); } let n = (b.len() as u64).min(self.size - self.pos) as usize; self.f.seek(SeekFrom::Start(self.off + self.pos))?; let k = self.f.read(&mut b[..n])?; self.pos += k as u64; Ok(k) } }
impl Seek for Slice { fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> { let n = match p { SeekFrom::Start(x) => x as i64, SeekFrom::End(x) => self.size as i64 + x, SeekFrom::Current(x) => self.pos as i64 + x }; if n < 0 { return Err(std::io::Error::other("до начала")); } self.pos = n as u64; Ok(self.pos) } }

/// картинка в папку программы; имя — отпечаток содержимого, поэтому одна и та же хранится один раз
fn save_pic(data: &[u8], ext: &str, cov_dir: &Path) -> String {
    let h = &sha1_hex(data)[..20]; let f = cov_dir.join(format!("{h}{ext}"));
    if std::fs::metadata(&f).map(|m| m.len() != data.len() as u64).unwrap_or(true) { let _ = std::fs::create_dir_all(cov_dir); if std::fs::write(&f, data).is_err() { return String::new(); } }
    f.to_string_lossy().to_string()
}
fn num(s: &str) -> u64 { s.split('/').next().unwrap_or("").trim().parse::<i64>().map(|x| x.max(0) as u64).unwrap_or(0) }
fn year(s: &str) -> String { let b = s.as_bytes(); (0..b.len().saturating_sub(3)).find(|&i| b[i..i + 4].iter().all(|c| c.is_ascii_digit())).map(|i| s[i..i + 4].to_string()).unwrap_or_default() }
fn nice(d: &str) -> String { let b = base(d); if let Some(x) = b.strip_suffix(VSEP) { let l = x.to_lowercase(); if l.ends_with(".iso") { x[..x.len() - 4].to_string() } else { x.to_string() } } else { b.to_string() } }
fn tag<'a>(t: &'a Map<String, Value>, k: &str) -> &'a str { t.get(k).and_then(|v| v.as_str()).unwrap_or("") }
fn or<'a>(a: &'a str, b: &'a str) -> &'a str { if a.is_empty() { b } else { a } }
/// SACD ISO: частота, каналы, длительность области, сжатие, тексты диска и CUE с треками (sacd.rs)
fn sacd_meta(p: &str, vfs: &Map<String, Value>, cov_dir: &Path) -> Value {
    let src = vfs.get(p).and_then(|v| v["src"].as_str()).unwrap_or("").to_string();
    let d = match File::open(&src).map_err(|e| e.to_string()).and_then(|mut f| crate::sacd::probe(&mut f)) { Ok(d) => d, Err(e) => return json!({ "codec": "SACD", "tags": {}, "err": e }) };
    let Some(a) = d.best() else { return json!({ "codec": "SACD", "tags": {}, "err": "в образе нет звуковой области" }) };
    let mut m = Meta { codec: format!("DSD64 SACD{}{}", if a.multi { " многоканальный" } else { "" }, if a.dst() { " (DST)" } else { "" }), sr: a.fs, ch: a.channels as u32, bits: 1, dur: a.total_frames as f64 / 75.0, ..Default::default() };
    if !d.title.is_empty() { m.tags.insert("ALBUM".into(), d.title.clone()); }
    if !d.artist.is_empty() { m.tags.insert("ALBUMARTIST".into(), d.artist.clone()); m.tags.insert("ARTIST".into(), d.artist.clone()); }
    if d.year > 1900 { m.tags.insert("DATE".into(), d.year.to_string()); }
    m.tags.insert("CUESHEET".into(), crate::sacd::cue_of(&d, a, "SACD.sacd"));
    meta_json(&m, cov_dir)
}
fn meta_json(m: &Meta, cov_dir: &Path) -> Value {
    let put = |p: &Option<Pic>| p.as_ref().map(|p| save_pic(&p.data, p.ext, cov_dir)).unwrap_or_default();
    json!({ "codec": m.codec, "sr": m.sr, "ch": m.ch, "bits": m.bits, "dur": m.dur, "kbps": m.kbps, "vbr": m.vbr, "tags": m.tags, "pv": PV, "cov": put(&m.pic), "back": put(&m.back), "covType": m.pic.as_ref().map(|p| p.ty), "covW": m.pic.as_ref().map(|p| p.w).unwrap_or(0), "covH": m.pic.as_ref().map(|p| p.h).unwrap_or(0), "video": m.video })
}
fn fmt_of(m: &Value) -> Value { json!({ "codec": m["codec"], "sr": m["sr"].as_u64().unwrap_or(0), "bits": m["bits"].as_u64().unwrap_or(0), "ch": m["ch"].as_u64().unwrap_or(0), "kbps": m["kbps"].as_u64().unwrap_or(0), "vbr": m["vbr"].as_bool().unwrap_or(false) }) }

fn album_key(t: &Value) -> String { format!("{}|{}", t["dir"].as_str().unwrap_or(""), t["albumTitle"].as_str().unwrap_or("")) }
/// своя обложка поверх найденной; прежняя остаётся рядом (cover0, back0) — её показывает «Вернуть»
fn own_dress(t: &mut Value, o: &Value) {
    let url = |p: &Value| p.as_str().map(|p| json!(format!("pulsefile://c/{}", fid(p)))); let mut own = String::new();
    if let (Some(big), Some(small)) = (url(&o["f"]["p"]), url(&o["f"]["t"])) { t["cover0"] = if t["coverBig"].is_string() { t["coverBig"].clone() } else { t["cover"].clone() }; t["cover"] = small; t["coverBig"] = big; own.push('f'); }
    if let Some(b) = url(&o["b"]["p"]) { t["back0"] = t["coverBack"].clone(); t["coverBack"] = b; own.push('b'); }
    t["own"] = json!(own);
}
/// картинка — в папку альбома: под именем, которое там уже есть (cover, folder, front / back), иначе cover или back
fn folder_put(dir: &str, side: &str, data: &[u8], ext: &str) -> Result<(String, Vec<Vec<String>>), String> {
    if dir.is_empty() || !Path::new(dir).is_dir() { return Err("в эту папку записать нельзя: альбом лежит внутри образа диска или папка недоступна".into()); }
    let want: &[&str] = if side == "b" { &["back"] } else { &["cover", "folder", "front"] };
    let mut have: Vec<String> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| !ext_of(n).is_empty() && is_img(n) && want.contains(&stem(n).to_lowercase().as_str())).collect();
    have.sort_by_key(|n| want.iter().position(|w| *w == stem(n).to_lowercase()));
    let st = have.first().map(|n| stem(n)).unwrap_or_else(|| want[0].to_string());
    let tmp = join(dir, &format!("{st}.pulse-tmp")); if let Err(e) = std::fs::write(&tmp, data) { let _ = std::fs::remove_file(&tmp); return Err(format!("в папку с музыкой записать не вышло: {e}")); }
    let mut done: Vec<Vec<String>> = vec![]; let back = |done: &Vec<Vec<String>>| { for x in done { let _ = std::fs::rename(&x[1], &x[0]); } };
    for n in have.iter().filter(|n| stem(n).to_lowercase() == st.to_lowercase()) {
        let from = join(dir, n); let mut to = format!("{from}.old"); let mut i = 2; while Path::new(&to).exists() { to = format!("{from}.old{i}"); i += 1; }
        if let Err(e) = std::fs::rename(&from, &to) { back(&done); let _ = std::fs::remove_file(&tmp); return Err(format!("прежняя обложка занята другой программой: {e}")); }
        done.push(vec![from, to]);
    }
    let out = join(dir, &format!("{st}{ext}"));
    if let Err(e) = std::fs::rename(&tmp, &out) { back(&done); let _ = std::fs::remove_file(&tmp); return Err(format!("в папку с музыкой записать не вышло: {e}")); }
    Ok((out, done))
}
/// убрать из папки свою картинку и вернуть прежние имена. Файл с тех пор поменяли — не трогаем ничего
fn folder_undo(e: &Value) {
    let Some(w) = e["w"].as_str() else { return };
    if Path::new(w).exists() { if std::fs::read(w).map(|d| sha1_hex(&d)).ok().as_deref() != e["h"].as_str() { return; } if std::fs::remove_file(w).is_err() { return; } }
    for x in e["r"].as_array().into_iter().flatten() { if let (Some(from), Some(to)) = (x[0].as_str(), x[1].as_str()) { if Path::new(to).exists() && !Path::new(from).exists() { let _ = std::fs::rename(to, from); } } }
}

impl Lib {
    pub fn load(p: &Path) -> Lib {
        let v: Value = std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}));
        let mut l = Lib { v: if v.is_object() { v } else { json!({}) } };
        for k in ["cache", "thumbs", "isoc", "files", "covers", "vfs", "imgs", "sides", "own"] { if !l.v[k].is_object() { l.v[k] = json!({}); } }
        for k in ["roots", "hidden", "tracks"] { if !l.v[k].is_array() { l.v[k] = json!([]); } }
        l.v["v"] = json!(1);
        l
    }
    pub fn save(&self, p: &Path) -> Result<(), String> {
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, self.v.to_string()).map_err(|e| e.to_string())?; std::fs::rename(&tmp, p).map_err(|e| e.to_string())
    }
    pub fn roots(&self) -> Vec<String> { self.v["roots"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() }
    /// окно: список папок и треков (как list() в local.js)
    pub fn list(&self, scanning: Option<(usize, usize, String)>) -> Value {
        let tracks = self.v["tracks"].as_array().cloned().unwrap_or_default();
        let files = self.v["files"].as_object().cloned().unwrap_or_default();
        let roots: Vec<Value> = self.roots().iter().map(|r| {
            let n = tracks.iter().filter(|t| { let d = t["dir"].as_str().unwrap_or(""); d == r || d.starts_with(&format!("{r}/")) || files.get(t["file"].as_str().unwrap_or("")).and_then(|x| x.as_str()) == Some(r.as_str()) }).count();
            json!({ "path": r, "name": if base(r).is_empty() { r.as_str() } else { base(r) }, "n": n })
        }).collect();
        let own = self.v["own"].as_object().cloned().unwrap_or_default();
        let ts: Vec<Value> = tracks.into_iter().map(|mut t| { if !own.is_empty() { if let Some(o) = own.get(&album_key(&t)) { own_dress(&mut t, o); } } if let Some(o) = t.as_object_mut() { let d = o.remove("dir").unwrap_or(Value::Null); o.insert("folder".into(), d); } t }).collect();
        json!({ "roots": roots, "tracks": ts, "scanning": scanning.map(|(d, t, n)| json!({ "done": d, "total": t, "name": n })), "hidden": self.v["hidden"].as_array().map(|a| a.len()).unwrap_or(0) })
    }
    /// добавить папки/файлы → сколько добавлено
    pub fn add_roots(&mut self, paths: &[String]) -> usize {
        let mut roots = self.roots(); let mut n = 0;
        for p0 in paths {
            if p0.is_empty() || !Path::new(p0).is_absolute() || !Path::new(p0).exists() { continue; }
            let p = p0.trim_end_matches(['/', '\\']).to_string();
            let p = if p.is_empty() { "/".to_string() } else if cfg!(windows) && p.ends_with(':') { format!("{p}\\") } else { p };
            let under = |a: &str, b: &str| a.len() > b.len() && a.starts_with(b) && (b.ends_with(SEP) || a[b.len()..].starts_with(SEP));
            if roots.iter().any(|r| p == *r || under(&p, r)) { continue; }
            roots.retain(|r| !under(r, &p)); roots.push(p); n += 1;
        }
        self.v["roots"] = json!(roots); n
    }
    pub fn remove_root(&mut self, root: &str) -> bool { let mut r = self.roots(); let b = r.len(); r.retain(|x| x != root); self.v["roots"] = json!(r); r.len() != b }
    pub fn hide(&mut self, ids: &[String]) -> usize {
        let want: HashSet<&str> = ids.iter().map(|s| s.as_str()).collect();
        let files = self.v["files"].as_object().cloned().unwrap_or_default();
        let mut ps: Vec<String> = vec![];
        for t in self.v["tracks"].as_array().cloned().unwrap_or_default() { if want.contains(t["id"].as_str().unwrap_or("")) { if let Some(p) = files.get(t["file"].as_str().unwrap_or("")).and_then(|x| x.as_str()) { if !ps.contains(&p.to_string()) { ps.push(p.into()); } } } }
        if ps.is_empty() { return 0; }
        let keys: HashSet<String> = ps.iter().map(|p| fid(p)).collect();
        let mut hid: Vec<String> = self.v["hidden"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        for p in &ps { if !hid.contains(p) { hid.push(p.clone()); } }
        self.v["hidden"] = json!(hid);
        let tr: Vec<Value> = self.v["tracks"].as_array().cloned().unwrap_or_default().into_iter().filter(|t| !keys.contains(t["file"].as_str().unwrap_or(""))).collect();
        self.v["tracks"] = json!(tr);
        ps.len()
    }
    /// Своя обложка альбома (side: "f" — спереди, "b" — сзади). Картинка хранится в папке программы, обложка из файлов не трогается;
    /// folder — положить её ещё и в папку с музыкой (прежний файл там получает окончание «.old»).
    pub fn own_set(&mut self, id: &str, side: &str, data: &[u8], cov_dir: &Path, folder: bool, thumb: &dyn Fn(&Path, &Path) -> bool) -> Result<(), String> {
        let side = if side == "b" { "b" } else { "f" };
        let t = self.v["tracks"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_str() == Some(id))).cloned().ok_or("альбом не найден")?;
        let (key, dir) = (album_key(&t), t["dir"].as_str().unwrap_or("").to_string());
        let ext = match art::sniff(data) { Some(art::Kind::Jpg) => ".jpg", Some(art::Kind::Png) => ".png", _ => return Err("подходит только JPEG или PNG".into()) };
        let big = save_pic(data, ext, cov_dir); if big.is_empty() { return Err("не удалось сохранить картинку".into()); }
        let mut small = big.clone();
        if data.len() > 300 * 1024 { let o = cov_dir.join(format!("t_{}.jpg", &sha1_hex(data)[..20])); if o.exists() || thumb(Path::new(&big), &o) { small = o.to_string_lossy().to_string(); } }
        let prev = self.v["own"][key.as_str()][side].clone();
        if prev["w"].is_string() { folder_undo(&prev); }
        let mut e = json!({ "p": big, "t": small });
        let res = if folder { folder_put(&dir, side, data, ext).map(|(w, rn)| { e["w"] = json!(w); e["h"] = json!(sha1_hex(data)); e["r"] = json!(rn); }) } else { Ok(()) };
        if !self.v["own"].is_object() { self.v["own"] = json!({}); }
        if !self.v["own"][key.as_str()].is_object() { self.v["own"][key.as_str()] = json!({}); }
        self.v["own"][key.as_str()][side] = e; res
    }
    /// вернуть обложку, которая была; true — менялось и что-то в папке с музыкой
    pub fn own_reset(&mut self, id: &str, side: &str) -> bool {
        let side = if side == "b" { "b" } else { "f" };
        let Some(key) = self.v["tracks"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_str() == Some(id))).map(album_key) else { return false };
        let Some(o) = self.v["own"].as_object_mut() else { return false }; let Some(a) = o.get_mut(&key).and_then(|x| x.as_object_mut()) else { return false };
        let e = a.remove(side).unwrap_or(Value::Null); if a.is_empty() { o.remove(&key); }
        if e["w"].is_string() { folder_undo(&e); true } else { false }
    }
    /// файлы своих обложек — чтобы программа отдавала их окну
    pub fn own_files(&self) -> Vec<String> {
        let mut out = vec![]; for a in self.v["own"].as_object().into_iter().flatten() { for s in ["f", "b"] { for k in ["p", "t"] { if let Some(p) = a.1[s][k].as_str() { out.push(p.to_string()); } } } } out
    }
    pub fn path_of(&self, id: &str) -> Option<String> {
        let t = self.v["tracks"].as_array()?.iter().find(|t| t["id"].as_str() == Some(id))?.clone();
        let p = self.v["files"][t["file"].as_str()?].as_str()?.to_string();
        Some(match self.v["vfs"].get(&p) { Some(v) => v["src"].as_str().unwrap_or(&p).to_string(), None => p })
    }

    /// Пересмотреть папки (как scan() в local.js).
    pub fn scan(&mut self, cx: &mut Ctx) {
        let roots = self.roots();
        let mut all: Vec<Ent> = vec![]; for r in &roots { walk(r, &mut all, 0); }
        let hid: HashSet<String> = self.v["hidden"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let old_isoc = self.v["isoc"].as_object().cloned().unwrap_or_default();
        let mut vfs = Map::new(); let mut isoc = Map::new();
        let mut extra: Vec<Ent> = vec![]; let mut extra_img: Vec<(String, IsoItem, String, f64)> = vec![]; let mut extra_cue: Vec<Ent> = vec![];
        for x in &all {
            if ext_of(&x.p) != "iso" || hid.contains(&x.p) { continue; }
            let old = old_isoc.get(&x.p).filter(|o| o["m"].as_f64() == Some(x.m) && o["s"].as_u64() == Some(x.s));
            let items: Vec<IsoItem> = match old {
                Some(o) => o["items"].as_array().map(|a| a.iter().map(|i| IsoItem { rel: i["rel"].as_str().unwrap_or("").into(), off: i["off"].as_u64().unwrap_or(0), size: i["size"].as_u64().unwrap_or(0) }).collect()).unwrap_or_default(),
                None => { (cx.progress)(0, 0, base(&x.p)); iso_list(Path::new(&x.p)).unwrap_or_else(|e| { (cx.log)(format!("своя музыка: образ не прочитан — {}: {e}", base(&x.p))); vec![] }) }
            };
            isoc.insert(x.p.clone(), json!({ "m": x.m, "s": x.s, "items": items.iter().map(|i| json!({ "rel": i.rel, "off": i.off, "size": i.size })).collect::<Vec<_>>() }));
            // 0.61 SACD ISO: внутри нет файловой системы со звуком — смотрим оглавление SACD. Область образа становится
            // одним виртуальным файлом DSD (sacd.rs), треки — разметкой CUE на нём (как у образа с CUE)
            if !items.iter().any(|i| { let e = ext_of(&i.rel); audio_codec(&e).is_some() || e == "cue" }) {
                let is = File::open(&x.p).ok().and_then(|mut f| crate::sacd::is_sacd(&mut f)).is_some();
                if is { let vp = format!("{}{VSEP}SACD.sacd", x.p); vfs.insert(vp.clone(), json!({ "src": x.p, "off": 0, "size": 0, "sacd": true })); if !hid.contains(&vp) { extra.push(Ent { p: vp, m: x.m, s: x.s, vd: None }); } }
            }
            for it in items {
                let vp = format!("{}{VSEP}{}", x.p, it.rel); let ext = ext_of(&it.rel);
                if audio_codec(&ext).is_some() && ext != "ape" && ext != "wv" { vfs.insert(vp.clone(), json!({ "src": x.p, "off": it.off, "size": it.size })); if !hid.contains(&vp) { extra.push(Ent { p: vp, m: x.m, s: it.size, vd: None }); } }
                else if ext == "cue" && it.size < 1 << 20 { vfs.insert(vp.clone(), json!({ "src": x.p, "off": it.off, "size": it.size })); extra_cue.push(Ent { p: vp, m: x.m, s: it.size, vd: None }); }
                else if is_img(&it.rel) && it.size < 20 << 20 { let vd = dirname(&vp); extra_img.push((x.p.clone(), it, vd, x.m)); }
            }
        }
        self.v["isoc"] = Value::Object(isoc);
        // CUE
        let read_all = |p: &str, vfs: &Map<String, Value>| -> Option<Vec<u8>> { let (mut r, n) = open_r(p, vfs)?; let b = read_at(&mut *r, 0, n.min(4 << 20) as usize); Some(b) };
        let mut cues: Vec<(String, Cue)> = vec![];
        let cue_paths: Vec<String> = all.iter().filter(|x| ext_of(&x.p) == "cue").map(|x| x.p.clone()).chain(extra_cue.iter().map(|x| x.p.clone())).collect();
        for cp in cue_paths {
            let Some(b) = read_all(&cp, &vfs) else { continue };
            let mut cue = parse_cue(&text_auto(&b)); let dir = dirname(&cp);
            for f in cue.files.iter_mut() {
                let l = f.name.to_lowercase(); if !(l.ends_with(".bin") || l.ends_with(".img")) || f.kind == "MOTOROLA" { continue; }
                let want = join(&dir, &sep_fix(&f.name)).to_lowercase();
                let Some(b) = all.iter().find(|y| y.p.to_lowercase() == want) else { continue };
                let vp = format!("{}{VSEP}audio-cd.wav", b.p); f.resolved = Some(vp.clone());
                if !vfs.contains_key(&vp) { vfs.insert(vp.clone(), json!({ "src": b.p, "off": 0, "size": b.s - b.s % 4, "wav": true })); if !hid.contains(&vp) { extra.push(Ent { p: vp, m: b.m, s: b.s, vd: None }); } }
            }
            cues.push((cp, cue));
        }
        let mut audio: Vec<Ent> = all.iter().filter(|x| audio_codec(&ext_of(&x.p)).is_some() && !hid.contains(&x.p)).map(|x| Ent { p: x.p.clone(), m: x.m, s: x.s, vd: None }).chain(extra).collect();
        let mut imgs: Vec<Ent> = all.iter().filter(|x| is_img(base(&x.p))).map(|x| Ent { p: x.p.clone(), m: x.m, s: x.s, vd: None }).collect();
        // 23.12 добавили файл, а не папку: обложка лежит рядом с ним
        {
            let mut have: HashSet<String> = imgs.iter().map(|x| x.p.clone()).collect();
            for r in roots.iter().filter(|r| Path::new(r.as_str()).is_file()) { for e in side_images(r) { if have.insert(e.p.clone()) { imgs.push(e); } } }
        }
        for (iso, it, vd, m) in extra_img {
            let safe: String = base(&it.rel).chars().map(|c| if c.is_alphanumeric() || ".- _".contains(c) { c } else { '_' }).collect();
            let f = cx.cov_dir.join(format!("iso-{}", fid(&iso))).join(format!("{}-{}", it.off, safe));
            if !f.exists() { if let Ok(mut fh) = File::open(&iso) { let b = read_at(&mut fh, it.off, it.size as usize); let _ = std::fs::create_dir_all(f.parent().unwrap()); let _ = std::fs::write(&f, b); } }
            imgs.push(Ent { p: f.to_string_lossy().to_string(), m, s: it.size, vd: Some(vd) });
        }
        let mut by_dir: HashMap<String, Vec<String>> = HashMap::new(); for x in &audio { by_dir.entry(dirname(&x.p)).or_default().push(x.p.clone()); }
        let mut img_dir: HashMap<String, Vec<String>> = HashMap::new(); let mut subs: HashMap<String, Vec<String>> = HashMap::new(); let mut info = HashMap::new(); let mut sides: HashMap<String, Vec<(String, f64, u64)>> = HashMap::new();
        for x in all.iter().filter(|x| is_side(base(&x.p))) { sides.entry(dirname(&x.p)).or_default().push((x.p.clone(), x.m, x.s)); }
        for x in &imgs { info.insert(x.p.clone(), (x.m, x.s)); }
        for x in &imgs { img_dir.entry(x.vd.clone().unwrap_or_else(|| dirname(&x.p))).or_default().push(x.p.clone()); }
        // теги (из кэша, если файл не менялся)
        let old_cache = self.v["cache"].as_object().cloned().unwrap_or_default();
        let mut cache = Map::new(); let mut meta: HashMap<String, Value> = HashMap::new();
        let total = audio.len(); let mut seen: HashMap<String, bool> = HashMap::new();
        for (i, x) in audio.iter().enumerate() {
            let old = old_cache.get(&x.p).filter(|o| o["m"].as_f64() == Some(x.m) && o["s"].as_u64() == Some(x.s) && o["meta"]["pv"].as_u64() == Some(PV) && ["cov", "back"].iter().all(|k| o["meta"][*k].as_str().map(|c| c.is_empty() || *seen.entry(c.to_string()).or_insert_with(|| Path::new(c).exists())).unwrap_or(true))).map(|o| o["meta"].clone());   // картинку из папки программы стёрли — читаем файл заново
            let mut m = match old { Some(m) => m, None => {
                let ext = if vfs.get(&x.p).map(|v| v["wav"].as_bool() == Some(true)).unwrap_or(false) { "wav".to_string() } else { ext_of(x.p.split(VSEP).last().unwrap_or(&x.p)) };
                if ext == "sacd" { sacd_meta(&x.p, &vfs, &cx.cov_dir) } else {
                match open_r(&x.p, &vfs) {
                    Some((mut r, n)) => {
                        if ext == "dsf" || ext == "dff" {
                            let mut mm = Meta { codec: ext.to_uppercase(), ..Default::default() };
                            if let Ok(f) = File::open(&x.p) { if let Ok(d) = crate::dsd::Reader::open(Box::new(f)) { mm.sr = d.info.fs; mm.ch = d.info.channels as u32; mm.bits = 1; mm.dur = d.info.duration(); mm.codec = format!("{} {}", d.info.grade(), d.info.kind); } }
                            if ext == "dsf" { let h = read_at(&mut *r, 0, 28); let mp = u64::from_le_bytes(h.get(20..28).and_then(|s| s.try_into().ok()).unwrap_or([0; 8])); if mp > 0 && mp < n { let mut t = Meta::default(); id3v2(&mut *r, mp, &mut t); fill(&mut mm, t); } }
                            if ext == "dff" { let mut t = Meta::default(); dff_id3(&mut *r, n, &mut t); fill(&mut mm, t); }
                            if mm.dur > 0.0 { mm.kbps = ((n * 8) as f64 / mm.dur / 1000.0).round() as u32; }
                            meta_json(&mm, &cx.cov_dir)
                        } else {
                            let mm = read_meta(&mut *r, n, &ext);
                            meta_json(&mm, &cx.cov_dir)
                        }
                    }
                    None if vfs.get(&x.p).map(|v| v["wav"].as_bool() == Some(true)).unwrap_or(false) => { let n = vfs[&x.p]["size"].as_f64().unwrap_or(0.0); json!({ "codec": "CD", "sr": 44100, "ch": 2, "bits": 16, "dur": n / 176400.0, "kbps": 1411, "vbr": false, "tags": {}, "pv": PV, "cov": "", "covType": null }) }
                    None => json!({ "codec": audio_codec(&ext).unwrap_or(""), "tags": {}, "err": "не открылся" }),
                }
                }
            } };
            if vfs.get(&x.p).map(|v| v["wav"].as_bool() == Some(true)).unwrap_or(false) { m["codec"] = json!("CD"); }
            cache.insert(x.p.clone(), json!({ "m": x.m, "s": x.s, "meta": m.clone() })); meta.insert(x.p.clone(), m);
            if i % 8 == 0 || i + 1 == total { (cx.progress)(i + 1, total, base(&dirname(&x.p))); }
        }
        self.v["cache"] = Value::Object(cache.clone());
        // .mp4 — это музыка, только если в нём нет кино: клипы и фильмы из тех же папок в «Мою музыку» не попадают
        audio.retain(|x| ext_of(&x.p) != "mp4" || meta.get(&x.p).map(|m| m["video"].as_bool() != Some(true) && m["dur"].as_f64().unwrap_or(0.0) > 0.0).unwrap_or(false));
        for d in img_dir.keys() { if is_sub(base(d)) { subs.entry(dirname(d)).or_default().push(d.clone()); } } for l in subs.values_mut() { l.sort_by(|a, b| natural_cmp(a, b)); }
        let mut audio_dirs: HashMap<String, usize> = HashMap::new(); let mut albums: HashMap<String, HashSet<String>> = HashMap::new();
        for x in &audio { let d = dirname(&x.p); *audio_dirs.entry(d.clone()).or_default() += 1; if let Some(a) = meta.get(&x.p).and_then(|m| m["tags"]["ALBUM"].as_str()) { albums.entry(d).or_default().insert(norm(a)); } }
        let mut kids: HashMap<String, usize> = HashMap::new(); for d in audio_dirs.keys() { *kids.entry(dirname(d)).or_default() += 1; }
        let take = |v: &mut Value, k: &str| v[k].as_object().cloned().unwrap_or_default();
        let fi = Finder { img_dir, subs, info, sides, audio_dirs, kids, old: take(&mut self.v, "imgs"), keep: Default::default(), old_sides: take(&mut self.v, "sides"), keep_sides: Default::default(), cov_dir: &cx.cov_dir.clone() };
        let mut memo: HashMap<(String, String), Found> = HashMap::new();
        let mut pick = |m: &Value, p: &str, dir: &str, album: &str, artist: &str| -> (String, bool, String) {
            let f = memo.entry((dir.to_string(), norm(album))).or_insert_with(|| { let mut n: Vec<String> = vec![format!("{artist} - {album}"), album.to_string(), nice(dir), artist.to_string()].into_iter().map(|x| x.to_lowercase()).collect(); if is_cd_dir(base(dir)) { n.push(base(&dirname(dir)).to_lowercase()); } n.retain(|x| !x.is_empty()); n.dedup(); fi.find(dir, &n, albums.get(dir).map(|a| a.len() > 1).unwrap_or(false)) }).clone();
            let (c, weak) = choose(m, fi.own(p), &f, &fi); let b = m["back"].as_str().filter(|x| !x.is_empty()).map(String::from).unwrap_or(f.back); let b = if b == c && !weak { String::new() } else { b }; (c, weak, b)
        };
        // треки
        let mut files = Map::new(); let mut covers = Map::new(); let mut out: Vec<Value> = vec![]; let mut used: HashSet<String> = HashSet::new();
        let cov_id = |p: &str, covers: &mut Map<String, Value>| -> String { if p.is_empty() { return String::new(); } let k = fid(p); covers.insert(k.clone(), json!(p)); format!("pulsefile://c/{k}") };
        let mut jobs: Vec<(Cue, String, String, bool)> = cues.into_iter().map(|(p, c)| (c, dirname(&p), p, false)).collect();
        for x in &audio { if let Some(cs) = meta.get(&x.p).and_then(|m| m["tags"]["CUESHEET"].as_str()) { let mut c = parse_cue(cs); if !c.files.is_empty() { for f in c.files.iter_mut() { f.name = base(&x.p).to_string(); } jobs.push((c, dirname(&x.p), x.p.clone(), true)); } } }
        for (cue, dir, src, embedded) in &jobs {
            let sib = by_dir.get(dir).cloned().unwrap_or_default();
            for f in &cue.files {
                let p = f.resolved.clone().or_else(|| resolve_cue_file(dir, &f.name, &sib)); let Some(p) = p else { continue };
                if used.contains(&p) || f.tracks.is_empty() { continue; } let Some(m) = meta.get(&p) else { continue };
                used.insert(p.clone()); let k = fid(&p); files.insert(k.clone(), json!(p));
                let ct = &cue.tags; let ft = m["tags"].as_object().cloned().unwrap_or_default();
                let g = |k: &str| ct.get(k).map(|s| s.as_str()).unwrap_or("");
                let album_title = or(or(g("TITLE"), tag(&ft, "ALBUM")), &nice(dir)).to_string();
                let album_artist = or(or(or(g("PERFORMER"), tag(&ft, "ALBUMARTIST")), tag(&ft, "ARTIST")), "Неизвестный артист").to_string();
                let (c, weak, b) = pick(m, &p, dir, &album_title, &album_artist); let (cov, back) = (cov_id(&c, &mut covers), cov_id(&b, &mut covers));
                let mdur = m["dur"].as_f64().unwrap_or(0.0);
                let file_name = if vfs.get(&p).map(|v| v["wav"].as_bool() == Some(true)).unwrap_or(false) { base(vfs[&p]["src"].as_str().unwrap_or(&p)).to_string() } else { base(p.split(VSEP).last().unwrap_or(&p)).to_string() };
                let disc = { let d = num(g("DISCNUMBER")); if d > 0 { d } else { 1 } };
                for (i, t) in f.tracks.iter().enumerate() {
                    let s = t.start; let e = f.tracks.get(i + 1).map(|n| n.start).unwrap_or(0.0); let dur = (if e > 0.0 { e } else { mdur }) - s;
                    let tt = |k: &str| t.tags.get(k).map(|s| s.as_str()).unwrap_or("");
                    out.push(json!({ "id": format!("loc:{k}-{}", t.n), "title": if tt("TITLE").is_empty() { format!("Трек {}", t.n) } else { tt("TITLE").to_string() }, "artist": or(tt("PERFORMER"), &album_artist), "albumArtist": album_artist, "albumTitle": album_title, "dir": dir, "n": t.n, "disc": disc,
                        "year": year(or(g("DATE"), tag(&ft, "DATE"))), "genre": or(g("GENRE"), tag(&ft, "GENRE")), "dur": dur.max(0.0), "cover": cov, "coverBack": back, "weak": weak, "file": k, "s": s, "e": e, "cue": true, "fmt": fmt_of(m), "m": cache.get(&p).and_then(|c| c["m"].as_f64()).unwrap_or(0.0), "size": cache.get(&p).and_then(|c| c["s"].as_u64()).unwrap_or(0),
                        "extra": { "label": or(or(g("LABEL"), tag(&ft, "LABEL")), tag(&ft, "ORGANIZATION")), "catalog": or(or(g("CATALOG"), g("CATALOGNUMBER")), tag(&ft, "CATALOGNUMBER")), "comment": or(g("COMMENT"), tag(&ft, "COMMENT")), "cueName": if *embedded { String::new() } else { base(src).to_string() }, "fileName": file_name } }));
                }
            }
        }
        for x in &audio {
            if used.contains(&x.p) { continue; }
            let m = meta.get(&x.p).cloned().unwrap_or_else(|| json!({ "tags": {} })); let t = m["tags"].as_object().cloned().unwrap_or_default(); let k = fid(&x.p); let d = dirname(&x.p);
            files.insert(k.clone(), json!(x.p));
            let fname = x.p.split(VSEP).last().unwrap_or(&x.p);
            let title = if tag(&t, "TITLE").is_empty() { let s = stem(fname); let b = s.as_bytes(); let mut i = 0; while i < b.len().min(3) && b[i].is_ascii_digit() { i += 1; } let j = { let mut j = i; while j < b.len() && " .-_".contains(b[j] as char) { j += 1; } j }; if i > 0 && j > i { s[j..].to_string() } else { s } } else { tag(&t, "TITLE").to_string() };
            let artist = or(or(tag(&t, "ARTIST"), tag(&t, "ALBUMARTIST")), "Неизвестный артист").to_string();
            let album = if tag(&t, "ALBUM").is_empty() { if is_cd_dir(base(&d)) { nice(&dirname(&d)) } else { nice(&d) } } else { tag(&t, "ALBUM").to_string() };
            let (c, weak, b) = pick(&m, &x.p, &d, &album, or(or(tag(&t, "ALBUMARTIST"), tag(&t, "ARTIST")), &artist)); let (cov, back) = (cov_id(&c, &mut covers), cov_id(&b, &mut covers));
            let disc = { let n = num(tag(&t, "DISCNUMBER")); if n > 0 { n } else { 1 } };
            out.push(json!({ "id": format!("loc:{k}"), "title": title, "artist": artist, "albumArtist": or(or(tag(&t, "ALBUMARTIST"), tag(&t, "ARTIST")), &artist), "albumTitle": album, "dir": d, "n": num(tag(&t, "TRACKNUMBER")), "disc": disc,
                "year": year(or(tag(&t, "DATE"), tag(&t, "YEAR"))), "genre": tag(&t, "GENRE"), "dur": m["dur"].as_f64().unwrap_or(0.0), "cover": cov, "coverBack": back, "weak": weak || tag(&t, "ALBUM").is_empty() && cov.is_empty(), "file": k, "s": 0, "e": 0, "cue": false, "fmt": fmt_of(&m), "m": x.m, "size": x.s,
                "extra": { "label": or(tag(&t, "LABEL"), tag(&t, "ORGANIZATION")), "catalog": tag(&t, "CATALOGNUMBER"), "comment": tag(&t, "COMMENT"), "fileName": base(fname) } }));
        }
        // у трека нет своей обложки, а у соседей по альбому (та же папка или соседний CD, тот же ALBUM в тегах) есть — берём её
        {
            let key = |t: &Value| -> Option<String> { let d = t["dir"].as_str()?; let a = norm(t["albumTitle"].as_str()?); if a.is_empty() { return None; } Some(format!("{}|{a}", if is_cd_dir(base(d)) { dirname(d) } else { d.to_string() })) };
            let tagged: HashSet<String> = audio.iter().filter(|x| meta.get(&x.p).map(|m| !m["tags"]["ALBUM"].as_str().unwrap_or("").is_empty()).unwrap_or(false)).map(|x| fid(&x.p)).collect();
            let mut good: HashMap<String, (Value, Value)> = HashMap::new();
            for t in &out { if t["weak"].as_bool() == Some(true) || t["cover"].as_str().unwrap_or("").is_empty() || !tagged.contains(t["file"].as_str().unwrap_or("")) { continue; } if let Some(k) = key(t) { good.entry(k).or_insert_with(|| (t["cover"].clone(), t["coverBack"].clone())); } }
            for t in out.iter_mut() {
                let need = t["weak"].as_bool() == Some(true) || t["cover"].as_str().unwrap_or("").is_empty(); let k = if need && (t["cue"].as_bool() == Some(true) || tagged.contains(t["file"].as_str().unwrap_or(""))) { key(t) } else { None };
                if let Some((c, b)) = k.and_then(|k| good.get(&k)) { t["cover"] = c.clone(); if t["coverBack"].as_str().unwrap_or("").is_empty() { t["coverBack"] = b.clone(); } }
                if t["coverBack"] == t["cover"] { t["coverBack"] = json!(""); } if let Some(o) = t.as_object_mut() { o.remove("weak"); }
            }
        }
        // маленькие копии обложек (400 точек) для списков: картинки из файлов бывают по 3000 точек
        (cx.progress)(total, total, "обложки");
        let old_thumbs = self.v["thumbs"].as_object().cloned().unwrap_or_default(); let mut keep = Map::new(); let mut done: HashMap<String, String> = HashMap::new(); let mut big: HashMap<String, String> = HashMap::new();
        for t in out.iter_mut() {
            let c = t["cover"].as_str().unwrap_or("").to_string(); if c.is_empty() { continue; }
            let Some(src) = covers.get(c.trim_start_matches("pulsefile://c/")).and_then(|x| x.as_str()).map(String::from) else { continue };
            let tp = done.entry(src.clone()).or_insert_with(|| thumb_of(&src, &old_thumbs, &mut keep, cx, fi.web(&src))).clone();
            t["coverBig"] = json!(c);
            // TIFF (сканы в раздачах), а на Mac ещё HEIC: окно их не показывает — полная обложка тоже переводится в JPEG
            for k in ["coverBig", "coverBack"] { let id = t[k].as_str().unwrap_or("").to_string(); let Some(o) = covers.get(id.trim_start_matches("pulsefile://c/")).and_then(|x| x.as_str()).map(String::from) else { continue }; if fi.web(&o) { continue; } let n = big.entry(o.clone()).or_insert_with(|| convert(&o, cx)).clone(); let nid = cov_id(&n, &mut covers); t[k] = json!(nid); }
            if tp != src { let tid = fid(&tp); covers.insert(tid.clone(), json!(tp)); t["cover"] = json!(format!("pulsefile://c/{tid}")); }
        }
        self.v["imgs"] = Value::Object(fi.keep.take()); self.v["sides"] = Value::Object(fi.keep_sides.take());
        self.v["thumbs"] = Value::Object(keep);
        self.v["files"] = Value::Object(files); self.v["covers"] = Value::Object(covers); self.v["vfs"] = Value::Object(vfs); self.v["tracks"] = json!(out);
    }
}

fn resolve_cue_file(dir: &str, name: &str, siblings: &[String]) -> Option<String> {
    let want = join(dir, &sep_fix(name));
    let low: HashMap<String, &String> = siblings.iter().map(|p| (p.to_lowercase(), p)).collect();
    if let Some(p) = low.get(&want.to_lowercase()) { return Some((*p).clone()); }
    let b = join(dir, &stem(name)).to_lowercase();
    for ext in ["flac", "mp3", "m4a", "m4b", "aac", "ogg", "oga", "opus", "wav", "webm", "weba", "ape", "wv", "aif", "aiff", "dsf", "dff"] { if let Some(p) = low.get(&format!("{b}.{ext}")) { return Some((*p).clone()); } }
    None
}

/// картинка, которую окно не показывает, → JPEG до 1600 точек («c_…»)
fn convert(src: &str, cx: &mut Ctx) -> String {
    let Ok(md) = std::fs::metadata(src) else { return String::new() }; let out = cx.cov_dir.join(format!("c_{}.jpg", &sha1_hex(format!("{src}|{}|{}", mtime_ms(&md), md.len()).as_bytes())[..20]));
    let _ = std::fs::create_dir_all(&cx.cov_dir); if out.exists() || (cx.thumb)(Path::new(src), &out) { out.to_string_lossy().to_string() } else { String::new() }
}
fn thumb_of(src: &str, old: &Map<String, Value>, keep: &mut Map<String, Value>, cx: &mut Ctx, web: bool) -> String {
    let Ok(md) = std::fs::metadata(src) else { return src.to_string() };
    let (m, s) = (mtime_ms(&md), md.len());
    if let Some(o) = old.get(src) { if o["m"].as_f64() == Some(m) && o["s"].as_u64() == Some(s) { let t = o["t"].as_str().unwrap_or(src).to_string(); if (t == src && ((s <= 300 * 1024 && web) || o["w"].as_u64() == Some(1))) || (t != src && Path::new(&t).exists()) { keep.insert(src.into(), o.clone()); return t; } } }
    let mut t = src.to_string();
    if s > 300 * 1024 || !web {
        let out = cx.cov_dir.join(format!("t_{}.jpg", &sha1_hex(format!("{src}|{m}|{s}").as_bytes())[..20]));
        let _ = std::fs::create_dir_all(&cx.cov_dir);
        if out.exists() || (cx.thumb)(Path::new(src), &out) { t = out.to_string_lossy().to_string(); }
    }
    keep.insert(src.into(), json!({ "m": m, "s": s, "t": t, "w": 1 }));   // w — уменьшить уже пробовали (до 23.12 на Windows не умели)
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sha1_and_fid_match_node() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        // node -e "crypto.createHash('sha1').update('/users/ivan/music/альбом/01 трек.flac').digest('hex').slice(0,16)"
        assert_eq!(fid("/Users/ivan/Music/Альбом/01 Трек.flac"), &sha1_hex("/users/ivan/music/альбом/01 трек.flac".as_bytes())[..16]);
    }
    #[test]
    fn cp1251_and_text() {
        assert_eq!(cp1251(&[0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2]), "Привет");
        assert_eq!(text_auto(&[0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2]), "Привет");
        assert_eq!(text_auto("Привет".as_bytes()), "Привет");
    }
    #[test]
    fn cue_parsing() {
        let c = parse_cue("PERFORMER \"Кино\"\nTITLE \"Группа крови\"\nREM DATE 1988\nFILE \"album.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Группа крови\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Закрой за мной дверь\"\n    INDEX 00 04:40:00\n    INDEX 01 04:42:37\n");
        assert_eq!(c.tags.get("PERFORMER").unwrap(), "Кино"); assert_eq!(c.tags.get("DATE").unwrap(), "1988");
        assert_eq!(c.files.len(), 1); assert_eq!(c.files[0].name, "album.wav"); assert_eq!(c.files[0].tracks.len(), 2);
        assert!((c.files[0].tracks[1].start - (4.0 * 60.0 + 42.0 + 37.0 / 75.0)).abs() < 1e-9);
        assert_eq!(c.files[0].tracks[1].tags.get("TITLE").unwrap(), "Закрой за мной дверь");
    }
    #[test]
    fn covers_near_single_file() {
        let t = std::env::temp_dir().join(format!("pulse-side-{}", std::process::id())); let _ = std::fs::remove_dir_all(&t);
        let al = t.join("Альбом"); let sc = al.join("Scans"); let many = t.join("Загрузки"); std::fs::create_dir_all(&sc).unwrap(); std::fs::create_dir_all(&many).unwrap();
        for p in [al.join("01.flac"), al.join("Folder.jpg"), sc.join("front.png"), many.join("Песня.mp3"), many.join("Песня.jpg"), many.join("отпуск1.jpg"), many.join("отпуск2.jpg"), many.join("отпуск3.jpg")] { std::fs::write(&p, if p.extension().unwrap() == "png" { art::tests::png(500, 500) } else { art::tests::jpg(500, 500, 400) }).unwrap(); }
        let run = |f: PathBuf| -> String {
            let mut l = Lib { v: json!({}) }; for k in ["cache", "thumbs", "isoc", "files", "covers", "vfs"] { l.v[k] = json!({}); } for k in ["roots", "hidden", "tracks"] { l.v[k] = json!([]); }
            assert_eq!(l.add_roots(&[f.to_string_lossy().to_string()]), 1);
            let mut pr = |_: usize, _: usize, _: &str| {}; let th = |_: &Path, _: &Path| false; let lg = |_: String| {};
            l.scan(&mut Ctx { cov_dir: t.join("cov"), progress: &mut pr, thumb: &th, log: &lg });
            let tr = l.v["tracks"].as_array().unwrap(); assert_eq!(tr.len(), 1);
            let c = tr[0]["cover"].as_str().unwrap().trim_start_matches("pulsefile://c/").to_string(); base(l.v["covers"][c.as_str()].as_str().unwrap_or("")).to_string()
        };
        assert_eq!(run(al.join("01.flac")), "Folder.jpg");
        assert_eq!(run(many.join("Песня.mp3")), "Песня.jpg", "чужие фото из «Загрузок» обложкой не становятся");
        std::fs::remove_file(many.join("Песня.jpg")).unwrap();
        assert_eq!(run(many.join("Песня.mp3")), "");
        let _ = std::fs::remove_dir_all(&t);
    }
    #[test]
    fn own_covers() {
        let t = std::env::temp_dir().join(format!("pulse-own-{}", std::process::id())); let _ = std::fs::remove_dir_all(&t);
        let al = t.join("m").join("Альбом"); std::fs::create_dir_all(&al).unwrap(); std::fs::write(al.join("01.flac"), b"x").unwrap(); std::fs::write(al.join("02.flac"), b"yy").unwrap();
        let old = art::tests::jpg(500, 500, 400); std::fs::write(al.join("Folder.jpg"), &old).unwrap(); let cov = t.join("cov");
        let mut l = Lib::load(&t.join("нет.json")); l.add_roots(&[al.to_string_lossy().to_string()]);
        let mut pr = |_: usize, _: usize, _: &str| {}; let th = |_: &Path, _: &Path| false; let lg = |_: String| {};
        l.scan(&mut Ctx { cov_dir: cov.clone(), progress: &mut pr, thumb: &th, log: &lg });
        let id = l.v["tracks"][0]["id"].as_str().unwrap().to_string(); let was = l.list(None)["tracks"][0]["cover"].clone(); assert!(was.as_str().unwrap().starts_with("pulsefile://c/"));
        let (new, new2) = (art::tests::jpg(600, 600, 700), art::tests::png(300, 300));
        // только в «Пульсе»: папка не тронута, меняется у всех песен альбома
        l.own_set(&id, "f", &new, &cov, false, &th).unwrap(); let v = l.list(None);
        for i in 0..2 { assert_ne!(v["tracks"][i]["cover"], was); assert_eq!(v["tracks"][i]["cover0"], was); assert_eq!(v["tracks"][i]["own"], "f"); }
        assert_eq!(std::fs::read(al.join("Folder.jpg")).unwrap(), old); assert_eq!(l.own_files().len(), 2); assert!(l.own_files().iter().all(|p| Path::new(p).exists()));
        // и в папку: прежняя сохраняется рядом, у замены то же имя
        l.own_set(&id, "f", &new2, &cov, true, &th).unwrap(); assert_eq!(std::fs::read(al.join("Folder.png")).unwrap(), new2); assert_eq!(std::fs::read(al.join("Folder.jpg.old")).unwrap(), old); assert!(!al.join("Folder.jpg").exists());
        l.own_set(&id, "f", &new, &cov, true, &th).unwrap(); assert_eq!(std::fs::read(al.join("Folder.jpg")).unwrap(), new); assert_eq!(std::fs::read(al.join("Folder.jpg.old")).unwrap(), old); assert!(!al.join("Folder.png").exists());
        l.own_set(&id, "b", &new2, &cov, true, &th).unwrap(); assert_eq!(std::fs::read(al.join("back.png")).unwrap(), new2); assert_eq!(l.list(None)["tracks"][1]["own"], "fb");
        // пересмотр папок свою обложку не теряет
        l.scan(&mut Ctx { cov_dir: cov.clone(), progress: &mut pr, thumb: &th, log: &lg }); assert_eq!(l.list(None)["tracks"][0]["own"], "fb");
        // вернуть как было
        assert!(l.own_reset(&id, "f")); assert!(l.own_reset(&id, "b")); assert_eq!(std::fs::read(al.join("Folder.jpg")).unwrap(), old); assert!(!al.join("Folder.jpg.old").exists() && !al.join("back.png").exists());
        assert!(l.v["own"].as_object().unwrap().is_empty()); assert_eq!(std::fs::read_dir(&al).unwrap().count(), 3);
        // не картинка и чужой номер
        assert!(l.own_set(&id, "f", b"not a picture at all", &cov, false, &th).is_err()); assert!(l.own_set("loc:нет", "f", &new, &cov, false, &th).is_err());
        // файл в папке с тех пор поменяли — не удаляем
        l.own_set(&id, "f", &new, &cov, true, &th).unwrap(); std::fs::write(al.join("Folder.jpg"), b"changed by someone").unwrap(); l.own_reset(&id, "f"); assert_eq!(std::fs::read(al.join("Folder.jpg")).unwrap(), b"changed by someone"); assert!(al.join("Folder.jpg.old").exists());
        let _ = std::fs::remove_dir_all(&t);
    }
    #[test]
    fn covers_pick_front() {
        let n = vec!["back in black".to_string()]; let k = |p: &str| name_rank(p, 0, &n);
        assert!(k("/a/Folder.jpg") < k("/a/01.jpg") && k("/a/01.jpg") < k("/a/spectr.png") && k("/a/spectr.png") < k("/a/back.jpg") && k("/a/cd1.jpg") == 7.0);
        assert!(k("/a/Back in Black.jpg") < 1.0 && k("/a/AC-DC - Back in Black (back).jpg") == 7.0 && k("/a/.folder.png") == 0.0);
        assert!(is_cd_dir("CD 1 - Live") && is_cd_dir("Disc2") && !is_cd_dir("Discography") && !is_cd_dir("CD Rip") && is_sub("Scans 600dpi"));
        assert!(is_back("cd 1") && is_back("cd1") && !is_back("cdk") && is_back("matrix"));
        assert!(is_cd_dir("CD2") && is_cd_dir("Диск 1") && !is_cd_dir("CDs"));
        assert_eq!(natural_cmp("2 a", "10 a"), std::cmp::Ordering::Less);
    }
    // ——— обложки: способы хранения, на которых раньше ничего не находилось (23.12) ———
    fn bx(t: &[u8], b: &[u8]) -> Vec<u8> { let mut o = ((b.len() + 8) as u32).to_be_bytes().to_vec(); o.extend(t); o.extend(b); o }
    fn frame(id: &str, b: &[u8], fl: u8) -> Vec<u8> { let mut o = id.as_bytes().to_vec(); o.extend((b.len() as u32).to_be_bytes()); o.extend([0, fl]); o.extend(b); o }
    fn id3(ver: u8, frames: &[Vec<u8>]) -> Vec<u8> { let b: Vec<u8> = frames.concat(); let n = b.len(); let mut o = vec![b'I', b'D', b'3', ver, 0, 0, (n >> 21) as u8 & 127, (n >> 14) as u8 & 127, (n >> 7) as u8 & 127, n as u8 & 127]; o.extend(b); o }
    fn apic(ty: u8, d: &[u8]) -> Vec<u8> { let mut o = b"\0image/jpeg\0".to_vec(); o.extend([ty, 0]); o.extend(d); o }
    fn got(b: Vec<u8>, ext: &str) -> (u32, u32) { let n = b.len() as u64; let m = read_meta(&mut std::io::Cursor::new(b), n, ext); (m.pic.map(|p| p.w).unwrap_or(0), m.back.map(|p| p.w).unwrap_or(0)) }
    #[test]
    fn covers_inside_files() {
        let (f, b) = (art::tests::jpg(600, 600, 900), art::tests::jpg(610, 610, 900));
        assert_eq!(got(id3(3, &[frame("APIC", &apic(4, &b), 0), frame("APIC", &apic(3, &f), 0)]), "mp3"), (600, 610), "оборот не становится обложкой");
        assert_eq!(got(id3(4, &[frame("APIC", &apic(3, &f), 0), frame("TALB", b"\x03x", 0)]), "mp3").0, 600, "длины старого iTunes");
        assert_eq!(got(id3(3, &[frame("APIC", &apic(3, &b[..50]), 0), frame("APIC", &apic(0, &f), 0)]), "mp3").0, 600, "битая — берём следующую");
        let a = apic(3, &f); let mut z = (a.len() as u32).to_be_bytes().to_vec(); z.extend([0x78, 1, 1]); z.extend((a.len() as u16).to_le_bytes()); z.extend((!(a.len() as u16)).to_le_bytes()); z.extend(&a); let (mut x, mut y) = (1u32, 0u32); for &c in &a { x = (x + c as u32) % 65521; y = (y + x) % 65521; } z.extend((y << 16 | x).to_be_bytes());
        assert_eq!(got(id3(3, &[frame("APIC", &z, 0x80)]), "mp3").0, 600, "сжатый кадр");
        let t = id3(3, &[frame("APIC", &a, 0)]); let mut w = b"RIFF\0\0\0\0WAVEdata\x04\0\0\0\0\0\0\0id3 ".to_vec(); w.extend((t.len() as u32).to_le_bytes()); w.extend(&t); assert_eq!(got(w, "wav").0, 600, "WAV: ID3 после звука");
        let mut w = b"FORM\0\0\0\0AIFFSSND\0\0\0\x04\0\0\0\0ID3 ".to_vec(); w.extend((t.len() as u32).to_be_bytes()); w.extend(&t); assert_eq!(got(w, "aiff").0, 600, "AIFF: ID3 после звука");
        let mut d = vec![0u8, 0, 0, 13, 0, 0, 0, 0]; d.extend(&f); let il = bx(b"ilst", &bx(b"covr", &bx(b"data", &d))); let hd = bx(b"hdlr", &[0; 25]);
        let qt = bx(b"moov", &bx(b"udta", &bx(b"meta", &[hd.clone(), il.clone()].concat()))); let std = bx(b"moov", &bx(b"udta", &bx(b"meta", &[vec![0; 4], hd, il].concat())));
        assert_eq!(got(qt, "m4a").0, 600, "meta без версии, как у QuickTime"); assert_eq!(got(std, "mp4").0, 600);
        let mut e = bx(b"free", b""); e.extend([0, 0, 0, 1]); e.extend(b"udta"); assert_eq!(got(bx(b"moov", &e), "m4a").0, 0, "обрыв в длине коробки раньше ронял программу"); assert_eq!(got(bx(b"moov", &bx(b"mvhd", &[1; 10])), "m4a").0, 0);
    }
    #[test]
    fn covers_from_texts_and_neighbours() {
        let t = std::env::temp_dir().join(format!("pulse-cov-{}", std::process::id())); let _ = std::fs::remove_dir_all(&t); let j = |w: u16| art::tests::jpg(w, w, 900);
        let put = |p: &str, d: &[u8]| { let f = t.join("m").join(p); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, d).unwrap(); };
        let alb = |n: &str, p: Option<(u8, u16)>| { let mut v = vec![frame("TALB", &[b"\x03", n.as_bytes()].concat(), 0)]; if let Some((ty, w)) = p { v.push(frame("APIC", &apic(ty, &j(w)), 0)); } id3(3, &v) };
        put("A/01.mp3", &alb("A", None)); put("A/x.nfo", "Обложка: моя картинка.jpg\r\n".as_bytes()); put("A/моя картинка.jpg", &j(700)); put("A/0.jpg", &j(300));
        put("B/1.mp3", &alb("B", Some((3, 600)))); put("B/2.mp3", &alb("B", None)); put("B/3.mp3", &alb("B", Some((4, 610))));
        put("C/CD1/1.mp3", &alb("C", None)); put("C/Scans/front.jpg", &j(710)); put("C/Scans/back.jpg", &j(610)); put("D/1.mp3", &alb("D", None)); put("D/cover.jpg", b"<html>404</html>"); put("D/folder.jpg", &j(720));
        let mut l = Lib::load(&t.join("нет")); l.add_roots(&[t.join("m").to_string_lossy().to_string()]); let mut pr = |_: usize, _: usize, _: &str| {}; let th = |_: &Path, _: &Path| false; let lg = |_: String| {};
        for _ in 0..2 { l.scan(&mut Ctx { cov_dir: t.join("cov"), progress: &mut pr, thumb: &th, log: &lg }); }
        let w = |v: &Value| { let id = v.as_str().unwrap_or("").trim_start_matches("pulsefile://c/").to_string(); art::probe_file(Path::new(l.v["covers"][id.as_str()].as_str().unwrap_or(""))).map(|i| i.w).unwrap_or(0) };
        let mut r: Vec<(String, u32, u32)> = l.v["tracks"].as_array().unwrap().iter().map(|x| (format!("{}{}", x["albumTitle"].as_str().unwrap(), stem(x["extra"]["fileName"].as_str().unwrap())), w(&x["coverBig"]), w(&x["coverBack"]))).collect(); r.sort();
        let r: Vec<(&str, u32, u32)> = r.iter().map(|x| (x.0.as_str(), x.1, x.2)).collect(); assert_eq!(r, vec![("A01", 700, 0), ("B1", 600, 0), ("B2", 600, 0), ("B3", 600, 610), ("C1", 710, 610), ("D1", 720, 0)]);
        let _ = std::fs::remove_dir_all(&t);
    }
}
