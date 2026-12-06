// SACD ISO (образ слоя SACD, Scarlet Book): чтение оглавления и звука без внешних библиотек.
//
// Образ — последовательность секторов по 2048 байт (у части рипов — по 2064: 12 байт заголовка + 2048 + 4).
//   • Master TOC — сектор 510 (копии 520, 530), подпись «SACDMTOC»: где лежат оглавления стерео- и многоканальной
//     области, год. Сектор 511 — «SACDText»: название альбома и исполнитель.
//   • Area TOC — «TWOCHTOC» (стерео) или «MULCHTOC» (многоканальная): частота (код 4 = 2,8224 МГц), число каналов,
//     формат кадров (0 — DST, 2 — DSD «3 кадра в 14 секторах», 3 — «3 в 16»), первый и последний сектор звука.
//     В следующих секторах области — «SACDTRL1» (сектор начала и длина каждого трека), «SACDTRL2» (время начала
//     и длительность: минуты, секунды, кадры по 1/75 с) и «SACDTTxt» (названия, исполнители, авторы).
//   • Звуковой сектор: байт заголовка (бит 0 — DST, биты 2–4 — число описаний кадров, 5–7 — число пакетов), затем
//     описания пакетов по 2 байта (бит 7 — начало кадра, биты 3–5 — тип: 2 звук, 3 доп. данные, 7 заполнение;
//     11 бит — длина), описания кадров (минуты, секунды, кадр; у DST ещё байт), затем сами пакеты подряд.
//     Несжатый DSD: кадр = 1/75 с всех каналов, байты каналов чередуются, старший бит — раньше (как в DSDIFF).
//
// Как играется: область отдаётся как виртуальный файл DSDIFF (заголовок + звук кадр за кадром), и его читает уже
// работающий dsd::Reader — без нового плеера и без изменений в нём. Треки — промежутки времени в этом файле (как
// треки из CUE). Сжатие DST пока не раскодируется: такие образы распознаются, треки видны, при попытке играть —
// понятное сообщение (декодер DST — отдельная задача, см. REC/AUDIT.md).
//
// Разметка структур сверена с описанием формата (Super Audio CD System Description, Part 2; Scarlet Book) и с
// открытыми проектами sacd-ripper (scarletbook.h) и sacd-rs (Apache-2.0); код написан заново.
// Всё чтение — с проверкой границ: повреждённый образ даёт ошибку, а не падение программы (в выпуске panic = abort).

use std::io::{Read, Seek, SeekFrom};

pub const FPS: u64 = 75;
const MTOC: u64 = 510;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geo { pub size: u64, pub skip: u64 }   // размер сектора в файле и смещение 2048 полезных байт в нём
const GEOS: [Geo; 2] = [Geo { size: 2048, skip: 0 }, Geo { size: 2064, skip: 12 }];

#[derive(Clone, Debug, Default)]
pub struct Track { pub n: u32, pub title: String, pub performer: String, pub composer: String, pub songwriter: String, pub lsn: u32, pub sectors: u32, pub start: u64, pub frames: u64 }
#[derive(Clone, Debug)]
pub struct Area { pub multi: bool, pub toc_lsn: u32, pub fs: u32, pub channels: u8, pub format: u8, pub first_lsn: u32, pub last_lsn: u32, pub total_frames: u64, pub tracks: Vec<Track> }
impl Area {
    pub fn dst(&self) -> bool { self.format == 0 }
    pub fn plain(&self) -> bool { self.format == 2 || self.format == 3 }
    /// байт на кадр 1/75 с всех каналов (несжатый DSD)
    pub fn frame_bytes(&self) -> u64 { self.channels as u64 * self.fs as u64 / FPS / 8 }
}
#[derive(Clone, Debug)]
pub struct Disc { pub geo: Geo, pub title: String, pub artist: String, pub year: u16, pub hybrid: bool, pub areas: Vec<Area> }
impl Disc {
    /// какую область играть: стерео без DST, иначе любую несжатую, иначе первую (её DST сообщит об ошибке)
    pub fn best(&self) -> Option<&Area> {
        self.areas.iter().find(|a| !a.multi && a.plain()).or_else(|| self.areas.iter().find(|a| a.plain())).or_else(|| self.areas.first())
    }
}

fn be16(b: &[u8], o: usize) -> u16 { b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]])).unwrap_or(0) }
fn be32(b: &[u8], o: usize) -> u32 { b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0) }
fn at(b: &[u8], o: usize) -> u8 { b.get(o).copied().unwrap_or(0) }
fn tc(m: u8, s: u8, f: u8) -> u64 { m as u64 * 60 * FPS + s as u64 * FPS + f as u64 }

/// Текст SACD: UTF-8, если он корректен, иначе Latin-1 (кодировки дисков в основном ISO 646 / ISO 8859-1)
fn text(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    let s = &b[..end];
    let t = match std::str::from_utf8(s) { Ok(x) => x.to_string(), Err(_) => s.iter().map(|&c| c as char).collect() };
    t.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}

pub fn read_sector<R: Read + Seek + ?Sized>(r: &mut R, geo: Geo, lsn: u64, buf: &mut [u8; 2048]) -> Result<(), String> {
    r.seek(SeekFrom::Start(lsn * geo.size + geo.skip)).map_err(|e| format!("сектор {lsn}: {e}"))?;
    r.read_exact(buf).map_err(|_| format!("образ обрывается на секторе {lsn}"))
}

/// Это образ SACD? (быстро: одна подпись)
pub fn is_sacd<R: Read + Seek + ?Sized>(r: &mut R) -> Option<Geo> {
    let mut b = [0u8; 2048];
    for g in GEOS { for k in [0u64, 10, 20] { if read_sector(r, g, MTOC + k, &mut b).is_ok() && &b[0..8] == b"SACDMTOC" { return Some(g); } } }
    None
}

pub fn probe<R: Read + Seek + ?Sized>(r: &mut R) -> Result<Disc, String> {
    let geo = is_sacd(r).ok_or("это не образ SACD (нет оглавления SACDMTOC)")?;
    let mut m = [0u8; 2048];
    // Master TOC хранится трижды — берём первую читаемую копию
    let mut ok = false;
    for k in [0u64, 10, 20] { if read_sector(r, geo, MTOC + k, &mut m).is_ok() && &m[0..8] == b"SACDMTOC" { ok = true; break; } }
    if !ok { return Err("оглавление SACD повреждено".into()); }
    let year = be16(&m, 120);
    let hybrid = at(&m, 80) & 0x80 != 0;
    let (mut title, mut artist) = (String::new(), String::new());
    let mut t = [0u8; 2048];
    if read_sector(r, geo, MTOC + 1, &mut t).is_ok() && &t[0..8] == b"SACDText" {
        let s = |o: usize| { let p = be16(&t, o) as usize; if p >= 8 && p < 2048 { text(&t[p..]) } else { String::new() } };
        title = s(16); artist = s(18);
        if title.is_empty() { title = s(32); }
        if artist.is_empty() { artist = s(34); }
    }
    let mut areas = Vec::new();
    for (lsn, len, multi) in [(be32(&m, 64), be16(&m, 84), false), (be32(&m, 72), be16(&m, 86), true)] {
        if lsn == 0 || len == 0 { continue; }
        match area(r, geo, lsn, len, multi) { Ok(a) => areas.push(a), Err(_) => continue }
    }
    if areas.is_empty() { return Err("в образе нет читаемых звуковых областей".into()); }
    Ok(Disc { geo, title, artist, year, hybrid, areas })
}

fn area<R: Read + Seek + ?Sized>(r: &mut R, geo: Geo, lsn: u32, len: u16, multi: bool) -> Result<Area, String> {
    let mut a = [0u8; 2048];
    read_sector(r, geo, lsn as u64, &mut a)?;
    let sig: &[u8] = if multi { b"MULCHTOC" } else { b"TWOCHTOC" };
    if &a[0..8] != sig { return Err("нет оглавления области".into()); }
    let fs = match at(&a, 20) { 4 => 2_822_400, x => return Err(format!("частота с кодом {x} не поддерживается")) };
    let format = at(&a, 21) & 0x0F;
    let channels = at(&a, 32);
    if !(1..=6).contains(&channels) { return Err("неверное число каналов".into()); }
    let total = tc(at(&a, 64), at(&a, 65), at(&a, 66));
    let count = (at(&a, 69) as usize).min(255);
    let (first, last) = (be32(&a, 72), be32(&a, 76));
    let mut tracks: Vec<Track> = (0..count).map(|i| Track { n: i as u32 + 1, ..Default::default() }).collect();
    // служебные секторы области — по подписям
    let mut s = [0u8; 2048];
    let size = (len as u32).clamp(1, 64);
    for k in 1..size {
        if read_sector(r, geo, (lsn + k) as u64, &mut s).is_err() { break; }
        match &s[0..8] {
            b"SACDTRL1" => for (i, t) in tracks.iter_mut().enumerate() { t.lsn = be32(&s, 8 + 4 * i); t.sectors = be32(&s, 8 + 1020 + 4 * i); },
            b"SACDTRL2" => for (i, t) in tracks.iter_mut().enumerate() { let o = 8 + 4 * i; let d = 8 + 1020 + 4 * i; t.start = tc(at(&s, o), at(&s, o + 1), at(&s, o + 2)); t.frames = tc(at(&s, d), at(&s, d + 1), at(&s, d + 2)); },
            b"SACDTTxt" => {
                for (i, t) in tracks.iter_mut().enumerate() {
                    let p = be16(&s, 8 + 2 * i) as usize; if p == 0 || p >= 2048 { continue; }
                    let n = at(&s, p) as usize; let mut q = p + 4;
                    for _ in 0..n.min(10) {
                        if q + 2 >= 2048 { break; }
                        let kind = at(&s, q); q += 2;   // тип и байт заполнения (0x20)
                        let v = text(&s[q..]);
                        q += s[q..].iter().position(|&c| c == 0).unwrap_or(2048 - q) + 1;
                        while q < 2048 && s[q] == 0 { q += 1; }
                        match kind { 1 => t.title = v, 2 => t.performer = v, 3 => t.songwriter = v, 4 => t.composer = v, _ => {} }
                    }
                }
            }
            _ => {}
        }
    }
    // время трека нужно для разметки; если SACDTRL2 нет — по секторам (кадр ≈ 14/3 сектора)
    if tracks.iter().all(|t| t.frames == 0) && first > 0 {
        for t in tracks.iter_mut() { t.start = (t.lsn.saturating_sub(first) as u64) * 3 / 14; t.frames = t.sectors as u64 * 3 / 14; }
    }
    tracks.retain(|t| t.frames > 0);
    if tracks.is_empty() { return Err("в области нет треков".into()); }
    let total = if total > 0 { total } else { tracks.iter().map(|t| t.start + t.frames).max().unwrap_or(0) };
    Ok(Area { multi, toc_lsn: lsn, fs, channels, format, first_lsn: first, last_lsn: last, total_frames: total, tracks })
}

// ---------- звуковые секторы ----------
#[derive(Debug, Default)]
#[allow(dead_code)]
struct Sec { dst: bool, packets: Vec<(bool, u8, usize, usize)>, frames: Vec<u64> }   // пакет: начало кадра, тип, смещение, длина
fn parse_sector(b: &[u8; 2048]) -> Option<Sec> {
    let h = b[0];
    let (np, nf, dst) = (((h >> 5) & 7) as usize, ((h >> 2) & 7) as usize, h & 1 == 1);
    let mut o = 1usize; let mut s = Sec { dst, ..Default::default() };
    let mut infos = Vec::with_capacity(np);
    for _ in 0..np { let (x, y) = (*b.get(o)?, *b.get(o + 1)?); o += 2; infos.push(((x & 0x80) != 0, (x >> 3) & 7, (((x & 7) as usize) << 8) | y as usize)); }
    for _ in 0..nf { let (m, sc, f) = (*b.get(o)?, *b.get(o + 1)?, *b.get(o + 2)?); o += if dst { 4 } else { 3 }; if sc > 59 || f > 74 { return None; } s.frames.push(tc(m, sc, f)); }
    for (st, ty, len) in infos { if o + len > 2048 { return None; } s.packets.push((st, ty, o, len)); o += len; }
    if s.packets.iter().filter(|p| p.0).count() != s.frames.len() { return None; }   // описаний кадров столько же, сколько начал кадров
    Some(s)
}

/// Область SACD как файл DSDIFF: читается кусками с любого места (Read + Seek) — его разбирает dsd::Reader.
pub struct AreaFile<R: Read + Seek> {
    r: R, geo: Geo, pub area: Area, head: Vec<u8>, fb: u64, frames: u64, base: u64, pos: u64,
    cache: Option<(u64, Vec<u8>)>,          // последний собранный кадр
    cur: Option<(u64, u64, usize)>,          // следующий кадр по порядку: (номер кадра, сектор, номер пакета с его началом)
}
impl<R: Read + Seek> AreaFile<R> {
    pub fn open(mut r: R, multi: Option<bool>) -> Result<AreaFile<R>, String> {
        let disc = probe(&mut r)?;
        let area = match multi { Some(m) => disc.areas.iter().find(|a| a.multi == m).cloned(), None => disc.best().cloned() }.ok_or("нужной области в образе нет")?;
        if area.dst() { return Err("SACD со сжатием DST пока не поддерживается: распаковка DST будет в следующих версиях".into()); }
        if !area.plain() { return Err(format!("формат кадров {} не поддерживается", area.format)); }
        let fb = area.frame_bytes(); let frames = area.total_frames;
        let mut f = AreaFile { r, geo: disc.geo, area, head: Vec::new(), fb, frames, base: 0, pos: 0, cache: None, cur: None };
        f.base = f.first_frame()?;
        f.head = dff_head(f.area.fs, f.area.channels, frames * fb);
        Ok(f)
    }
    pub fn len(&self) -> u64 { self.head.len() as u64 + self.frames * self.fb }
    // время первого кадра области (обычно 00:00:00) — от него считаются треки
    fn first_frame(&mut self) -> Result<u64, String> {
        let mut b = [0u8; 2048];
        for k in 0..64u64 {
            let lsn = self.area.first_lsn as u64 + k; if lsn > self.area.last_lsn as u64 { break; }
            read_sector(&mut self.r, self.geo, lsn, &mut b)?;
            if let Some(s) = parse_sector(&b) { if let Some(&f) = s.frames.first() { return Ok(f); } }
        }
        Err("в области нет звуковых кадров".into())
    }
    // сектор, где начинается кадр n (номер от начала области): оценка по 14/3 сектора на кадр и поправка по меткам времени
    fn find(&mut self, n: u64) -> Result<(u64, usize), String> {
        let (lo, hi) = (self.area.first_lsn as u64, self.area.last_lsn as u64);
        let want = self.base + n;
        let per = if self.area.format == 3 { 16.0 / 3.0 } else { 14.0 / 3.0 };
        let mut lsn = (lo as f64 + n as f64 * per) as u64;
        let mut b = [0u8; 2048];
        for _ in 0..24 {
            lsn = lsn.clamp(lo, hi);
            // ближайший сектор с метками кадров (не больше 16 секторов вперёд)
            let mut found = None;
            for k in 0..16u64 {
                let l = lsn + k; if l > hi { break; }
                read_sector(&mut self.r, self.geo, l, &mut b)?;
                if let Some(s) = parse_sector(&b) { if !s.frames.is_empty() { found = Some((l, s)); break; } }
            }
            let Some((l, s)) = found else { if lsn <= lo { break; } lsn = lsn.saturating_sub(32); continue; };
            if let Some(i) = s.frames.iter().position(|&f| f == want) {
                let pi = s.packets.iter().enumerate().filter(|p| p.1 .0).nth(i).map(|p| p.0).ok_or("повреждённый сектор")?;
                return Ok((l, pi));
            }
            let (f0, f1) = (s.frames[0], *s.frames.last().unwrap_or(&s.frames[0]));
            if want < f0 { let d = ((f0 - want) as f64 * per).ceil() as u64; lsn = l.saturating_sub(d.max(1)); }
            else { let d = ((want - f1) as f64 * per) as u64; lsn = l + d.max(1); }
            if lsn < lo && l == lo { break; }
        }
        Err(format!("кадр {n} не найден в образе"))
    }
    /// кадр n (все каналы, байты чередуются) — ровно fb байт; повреждённое место — тишина DSD (0x69)
    fn frame(&mut self, n: u64) -> Result<Vec<u8>, String> {
        if let Some((k, v)) = &self.cache { if *k == n { return Ok(v.clone()); } }
        let (mut lsn, mut pi) = match self.cur { Some((k, l, p)) if k == n => (l, p), _ => self.find(n)? };
        let mut out = Vec::with_capacity(self.fb as usize);
        let mut b = [0u8; 2048]; let mut started = false; let mut next = None;
        'sectors: while lsn <= self.area.last_lsn as u64 {
            read_sector(&mut self.r, self.geo, lsn, &mut b)?;
            let Some(s) = parse_sector(&b) else { lsn += 1; pi = 0; continue };
            for (i, &(st, ty, off, len)) in s.packets.iter().enumerate().skip(pi) {
                if st && started { next = Some((n + 1, lsn, i)); break 'sectors; }
                if st { started = true; }
                if started && ty == 2 { out.extend_from_slice(&b[off..off + len]); }
            }
            lsn += 1; pi = 0;
        }
        out.resize(self.fb as usize, 0x69);
        self.cur = next;
        self.cache = Some((n, out.clone()));
        Ok(out)
    }
}
impl<R: Read + Seek> Read for AreaFile<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let total = self.len(); if self.pos >= total || buf.is_empty() { return Ok(0); }
        let h = self.head.len() as u64;
        if self.pos < h { let n = ((h - self.pos) as usize).min(buf.len()); buf[..n].copy_from_slice(&self.head[self.pos as usize..self.pos as usize + n]); self.pos += n as u64; return Ok(n); }
        let d = self.pos - h; let k = d / self.fb; let within = (d % self.fb) as usize;
        let fr = self.frame(k).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        let n = (fr.len() - within).min(buf.len()); buf[..n].copy_from_slice(&fr[within..within + n]); self.pos += n as u64;
        Ok(n)
    }
}
impl<R: Read + Seek> Seek for AreaFile<R> {
    fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
        let len = self.len() as i64;
        let np = match p { SeekFrom::Start(x) => x as i64, SeekFrom::End(x) => len + x, SeekFrom::Current(x) => self.pos as i64 + x };
        if np < 0 { return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "перед началом")); }
        self.pos = np as u64; Ok(self.pos)
    }
}

/// заголовок DSDIFF: FRM8 / DSD / FVER / PROP(FS, CHNL, CMPR) / DSD-блок длиной data
pub fn dff_head(fs: u32, ch: u8, data: u64) -> Vec<u8> {
    let ids: [&[u8; 4]; 6] = match ch { 2 => [b"SLFT", b"SRGT", b"    ", b"    ", b"    ", b"    "], 5 => [b"MLFT", b"MRGT", b"C   ", b"LS  ", b"RS  ", b"    "], _ => [b"MLFT", b"MRGT", b"C   ", b"LFE ", b"LS  ", b"RS  "] };
    let mut prop = Vec::new(); prop.extend_from_slice(b"SND ");
    prop.extend_from_slice(b"FS  "); prop.extend_from_slice(&4u64.to_be_bytes()); prop.extend_from_slice(&fs.to_be_bytes());
    let cl = 2 + 4 * ch as u64; prop.extend_from_slice(b"CHNL"); prop.extend_from_slice(&cl.to_be_bytes()); prop.extend_from_slice(&(ch as u16).to_be_bytes());
    for i in 0..ch as usize { prop.extend_from_slice(ids[i.min(5)]); }
    prop.extend_from_slice(b"CMPR"); prop.extend_from_slice(&20u64.to_be_bytes()); prop.extend_from_slice(b"DSD "); prop.push(14); prop.extend_from_slice(b"not compressed"); prop.push(0);
    let mut v = Vec::new();
    let body_len = 4 + 12 + 4 + 12 + prop.len() as u64 + 12 + data;
    v.extend_from_slice(b"FRM8"); v.extend_from_slice(&body_len.to_be_bytes()); v.extend_from_slice(b"DSD ");
    v.extend_from_slice(b"FVER"); v.extend_from_slice(&4u64.to_be_bytes()); v.extend_from_slice(&0x01050000u32.to_be_bytes());
    v.extend_from_slice(b"PROP"); v.extend_from_slice(&(prop.len() as u64).to_be_bytes()); v.extend_from_slice(&prop);
    v.extend_from_slice(b"DSD "); v.extend_from_slice(&data.to_be_bytes());
    v
}

/// CUE для медиатеки: треки как промежутки виртуального файла (время в кадрах 1/75 с — как в CUE)
pub fn cue_of(d: &Disc, a: &Area, file: &str) -> String {
    let q = |s: &str| s.replace('"', "'");
    let mut c = String::new();
    if !d.artist.is_empty() { c += &format!("PERFORMER \"{}\"\n", q(&d.artist)); }
    if !d.title.is_empty() { c += &format!("TITLE \"{}\"\n", q(&d.title)); }
    if d.year > 1900 { c += &format!("REM DATE {}\n", d.year); }
    c += &format!("FILE \"{}\" WAVE\n", q(file));
    for t in &a.tracks {
        c += &format!("  TRACK {:02} AUDIO\n", t.n);
        if !t.title.is_empty() { c += &format!("    TITLE \"{}\"\n", q(&t.title)); }
        let p = if !t.performer.is_empty() { &t.performer } else { &d.artist };
        if !p.is_empty() { c += &format!("    PERFORMER \"{}\"\n", q(p)); }
        if !t.composer.is_empty() { c += &format!("    REM COMPOSER \"{}\"\n", q(&t.composer)); }
        let f = t.start; c += &format!("    INDEX 01 {:02}:{:02}:{:02}\n", f / (60 * FPS), f / FPS % 60, f % FPS);
    }
    c
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Cursor;

    // ---- сборщик образа SACD для проверок: стерео (или многоканальная) область, несжатый DSD, треки, тексты ----
    pub struct Spec { pub fs_code: u8, pub ch: u8, pub format: u8, pub tracks: Vec<(String, String, u64)>, pub dst_flag: bool, pub geo: Geo, pub title: String, pub artist: String }
    impl Default for Spec { fn default() -> Self { Spec { fs_code: 4, ch: 2, format: 2, tracks: vec![], dst_flag: false, geo: GEOS[0], title: "Альбом".into(), artist: "Исполнитель".into() } } }
    // данные: кадры подряд (каждый — fb байт), из них — секторы с пакетами по правилам Scarlet Book
    pub fn build(spec: &Spec, audio: &[u8]) -> Vec<u8> {
        let fb = spec.ch as usize * 2_822_400 / 75 / 8;
        let nframes = audio.len() / fb;
        let first = 600u32;
        // упаковка в секторы
        let mut secs: Vec<[u8; 2048]> = Vec::new();
        let (mut fi, mut fo) = (0usize, 0usize);
        while fi < nframes {
            let mut s = [0u8; 2048];
            let mut infos: Vec<(bool, usize)> = vec![]; let mut frames: Vec<u64> = vec![]; let mut data: Vec<u8> = vec![];
            let mut used = 1usize;
            while fi < nframes && infos.len() < 7 {
                let start = fo == 0;
                if start && frames.len() >= 7 { break; }
                let cost = 2 + if start { if spec.dst_flag { 4 } else { 3 } } else { 0 };
                if used + cost + 1 > 2048 { break; }
                let len = (fb - fo).min(2048 - used - cost).min(2047);
                infos.push((start, len)); if start { frames.push(fi as u64); }
                data.extend_from_slice(&audio[fi * fb + fo..fi * fb + fo + len]);
                used += cost + len; fo += len; if fo == fb { fi += 1; fo = 0; }
            }
            s[0] = ((infos.len() as u8) << 5) | ((frames.len() as u8) << 2) | spec.dst_flag as u8;
            let mut o = 1;
            for &(st, len) in &infos { s[o] = (if st { 0x80 } else { 0 }) | (2 << 3) | ((len >> 8) as u8 & 7); s[o + 1] = (len & 0xFF) as u8; o += 2; }
            for &f in &frames { s[o] = (f / (60 * 75)) as u8; s[o + 1] = (f / 75 % 60) as u8; s[o + 2] = (f % 75) as u8; o += if spec.dst_flag { 4 } else { 3 }; }
            s[o..o + data.len()].copy_from_slice(&data);
            secs.push(s);
        }
        let last = first + secs.len() as u32 - 1;
        let total_sectors = last as usize + 10;
        let mut img = vec![[0u8; 2048]; total_sectors];
        // Master TOC
        let m = &mut img[510]; m[0..8].copy_from_slice(b"SACDMTOC"); m[8] = 1; m[9] = 20;
        m[64..68].copy_from_slice(&540u32.to_be_bytes()); m[84..86].copy_from_slice(&5u16.to_be_bytes()); m[120..122].copy_from_slice(&2003u16.to_be_bytes()); m[80] = 0x80;
        img[520] = img[510]; img[530] = img[510];
        // Master text
        let t = &mut img[511]; t[0..8].copy_from_slice(b"SACDText");
        let put = |t: &mut [u8; 2048], at: usize, s: &str| { t[at..at + s.len()].copy_from_slice(s.as_bytes()); };
        t[16..18].copy_from_slice(&64u16.to_be_bytes()); t[18..20].copy_from_slice(&256u16.to_be_bytes());
        put(t, 64, &spec.title); put(t, 256, &spec.artist);
        // Area TOC
        let a = &mut img[540]; a[0..8].copy_from_slice(if spec.ch > 2 { b"MULCHTOC" } else { b"TWOCHTOC" }); a[10..12].copy_from_slice(&5u16.to_be_bytes());
        a[20] = spec.fs_code; a[21] = spec.format; a[32] = spec.ch;
        let tot = nframes as u64; a[64] = (tot / 4500) as u8; a[65] = (tot / 75 % 60) as u8; a[66] = (tot % 75) as u8;
        a[69] = spec.tracks.len() as u8; a[72..76].copy_from_slice(&first.to_be_bytes()); a[76..80].copy_from_slice(&last.to_be_bytes());
        if spec.ch > 2 { let m = &mut img[510]; m[64..68].copy_from_slice(&0u32.to_be_bytes()); m[72..76].copy_from_slice(&540u32.to_be_bytes()); m[86..88].copy_from_slice(&5u16.to_be_bytes()); img[520] = img[510]; }
        // треки: SACDTRL1, SACDTRL2, SACDTTxt
        let (mut l1, mut l2, mut tx) = ([0u8; 2048], [0u8; 2048], [0u8; 2048]);
        l1[0..8].copy_from_slice(b"SACDTRL1"); l2[0..8].copy_from_slice(b"SACDTRL2"); tx[0..8].copy_from_slice(b"SACDTTxt");
        let mut st = 0u64; let mut tp = 8 + 2 * spec.tracks.len() + 8;
        for (i, (title, perf, fr)) in spec.tracks.iter().enumerate() {
            let lsn = first + (st * 14 / 3) as u32; let sz = (*fr * 14 / 3) as u32;
            l1[8 + 4 * i..12 + 4 * i].copy_from_slice(&lsn.to_be_bytes()); l1[1028 + 4 * i..1032 + 4 * i].copy_from_slice(&sz.to_be_bytes());
            let o = 8 + 4 * i; l2[o] = (st / 4500) as u8; l2[o + 1] = (st / 75 % 60) as u8; l2[o + 2] = (st % 75) as u8;
            let d = 1028 + 4 * i; l2[d] = (fr / 4500) as u8; l2[d + 1] = (fr / 75 % 60) as u8; l2[d + 2] = (fr % 75) as u8;
            tx[8 + 2 * i..10 + 2 * i].copy_from_slice(&(tp as u16).to_be_bytes());
            tx[tp] = 2; tp += 4;
            tx[tp] = 1; tx[tp + 1] = 0x20; tp += 2; tx[tp..tp + title.len()].copy_from_slice(title.as_bytes()); tp += title.len() + 1; tp = (tp + 3) / 4 * 4;
            tx[tp] = 2; tx[tp + 1] = 0x20; tp += 2; tx[tp..tp + perf.len()].copy_from_slice(perf.as_bytes()); tp += perf.len() + 1; tp = (tp + 3) / 4 * 4;
            st += fr;
        }
        img[541] = l1; img[542] = l2; img[543] = tx;
        for (i, s) in secs.into_iter().enumerate() { img[first as usize + i] = s; }
        let mut out = Vec::with_capacity(total_sectors * spec.geo.size as usize);
        for s in img { if spec.geo.size == 2064 { out.extend_from_slice(&[0u8; 12]); out.extend_from_slice(&s); out.extend_from_slice(&[0u8; 4]); } else { out.extend_from_slice(&s); } }
        out
    }
    // стерео: байты каналов чередуются (как DSDIFF)
    pub fn interleave(d: &[Vec<u8>; 2], frames: usize) -> Vec<u8> {
        let per = 2_822_400 / 75 / 8; let mut v = Vec::with_capacity(frames * per * 2);
        for i in 0..frames * per { v.push(*d[0].get(i).unwrap_or(&0x69)); v.push(*d[1].get(i).unwrap_or(&0x69)); }
        v
    }
    fn spec3() -> Spec { Spec { tracks: vec![("Первый".into(), "Оркестр".into(), 75), ("Второй".into(), "Оркестр".into(), 150), ("Третий".into(), "Solist".into(), 75)], ..Default::default() } }

    #[test]
    fn reads_toc_tracks_and_text() {
        let audio: Vec<u8> = (0..300 * 9408).map(|i| (i % 251) as u8).collect();
        let img = build(&spec3(), &audio);
        let d = probe(&mut Cursor::new(&img)).unwrap();
        assert_eq!((d.title.as_str(), d.artist.as_str(), d.year, d.hybrid), ("Альбом", "Исполнитель", 2003, true));
        let a = d.best().unwrap();
        assert!(!a.multi && a.plain() && a.channels == 2 && a.fs == 2_822_400);
        assert_eq!(a.tracks.len(), 3);
        assert_eq!(a.tracks.iter().map(|t| (t.title.as_str(), t.performer.as_str(), t.start, t.frames)).collect::<Vec<_>>(), vec![("Первый", "Оркестр", 0, 75), ("Второй", "Оркестр", 75, 150), ("Третий", "Solist", 225, 75)]);
        let cue = cue_of(&d, a, "sacd.dff");
        assert!(cue.contains("TRACK 02 AUDIO\n    TITLE \"Второй\"") && cue.contains("INDEX 01 00:01:00") && cue.contains("INDEX 01 00:03:00"), "{cue}");
    }

    #[test]
    fn virtual_file_equals_audio_and_seeks() {
        let audio: Vec<u8> = (0..300 * 9408).map(|i| ((i * 7) % 253) as u8).collect();
        let img = build(&spec3(), &audio);
        let mut f = AreaFile::open(Cursor::new(img), None).unwrap();
        let h = f.head.len();
        let mut all = Vec::new(); f.read_to_end(&mut all).unwrap();
        assert_eq!(&all[h..], &audio[..], "весь звук области — байт в байт");
        // случайный доступ: середина кадра, конец, назад
        for at in [9408 * 137 + 5000, 9408 * 3, 9408 * 299 + 9000, 17] {
            f.seek(SeekFrom::Start((h + at) as u64)).unwrap(); let mut b = [0u8; 700]; let n = f.read(&mut b).unwrap();
            assert_eq!(&b[..n], &audio[at..at + n], "с места {at}");
        }
    }

    #[test]
    fn sectors_of_2064_bytes() {
        let audio: Vec<u8> = (0..150 * 9408).map(|i| (i % 249) as u8).collect();
        let img = build(&Spec { geo: GEOS[1], tracks: vec![("A".into(), "B".into(), 150)], ..Default::default() }, &audio);
        let mut f = AreaFile::open(Cursor::new(img), None).unwrap();
        let mut all = Vec::new(); f.read_to_end(&mut all).unwrap();
        assert_eq!(&all[f.head.len()..], &audio[..]);
    }

    #[test]
    fn plays_through_existing_dsd_reader() {
        // настоящий DSD: синус 1 кГц слева, 3 кГц справа → образ → виртуальный DFF → dsd::Reader → PCM
        let d = crate::dsd::tests::modulate(2_822_400, 2.0, [1000.0, 3000.0], 0.5);
        let audio = interleave(&d, 150);
        let img = build(&Spec { tracks: vec![("Тон".into(), "Тест".into(), 150)], ..Default::default() }, &audio);
        let f = AreaFile::open(Cursor::new(img), None).unwrap();
        let mut r = crate::dsd::Reader::open(Box::new(f)).unwrap();
        assert_eq!((r.info.kind, r.out_rate(), r.info.grade().as_str()), ("DFF", 88200, "DSD64"));
        assert!((r.info.duration() - 2.0).abs() < 0.01, "длительность {}", r.info.duration());
        let (mut l, mut rr) = (Vec::new(), Vec::new()); while let Some((a, b)) = r.next(4096).unwrap() { l.extend(a); rr.extend(b); }
        let (al, sl) = crate::dsd::tests::fit(&l[8820..160000], 88200.0, 1000.0); let (ar, sr) = crate::dsd::tests::fit(&rr[8820..160000], 88200.0, 3000.0);
        eprintln!("SACD → PCM: L {al:.4} / {sl:.1} дБ, R {ar:.4} / {sr:.1} дБ");
        assert!((al - 0.5).abs() < 0.01 && (ar - 0.5).abs() < 0.01 && sl > 60.0 && sr > 60.0);
        // перемотка в середину трека — звук тот же, что при непрерывном чтении
        r.seek(1.3).unwrap(); let (a, _) = r.next(4096).unwrap().unwrap(); let k = (1.3 * 88200.0) as usize;
        let diff = (40..4000).map(|i| (a[i] - l[k + i]).abs()).fold(0f32, f32::max);
        assert!(diff < 1e-3, "после перемотки {diff}");
    }

    #[test]
    fn dst_is_recognised_but_not_played() {
        let audio: Vec<u8> = vec![0x69; 75 * 9408];
        let img = build(&Spec { format: 0, dst_flag: true, tracks: vec![("A".into(), "B".into(), 75)], ..Default::default() }, &audio);
        let d = probe(&mut Cursor::new(&img)).unwrap();
        assert!(d.best().unwrap().dst());
        let e = AreaFile::open(Cursor::new(img), None).err().unwrap();
        assert!(e.contains("DST"), "{e}");
    }

    #[test]
    fn multichannel_area_is_found() {
        let fb6 = 6 * 2_822_400 / 75 / 8;
        let audio: Vec<u8> = (0..75 * fb6).map(|i| (i % 241) as u8).collect();
        let img = build(&Spec { ch: 6, format: 2, tracks: vec![("A".into(), "B".into(), 75)], ..Default::default() }, &audio);
        let d = probe(&mut Cursor::new(&img)).unwrap();
        let a = d.best().unwrap(); assert!(a.multi && a.channels == 6);
        let mut f = AreaFile::open(Cursor::new(img), None).unwrap();
        let mut all = Vec::new(); f.read_to_end(&mut all).unwrap(); assert_eq!(&all[f.head.len()..], &audio[..]);
        let r = crate::dsd::Reader::open(Box::new(f)).unwrap(); assert_eq!(r.info.channels, 6);
    }

    #[test]
    fn damaged_images_fail_softly() {
        assert!(probe(&mut Cursor::new(vec![0u8; 4096])).is_err(), "не SACD");
        assert!(probe(&mut Cursor::new(vec![0xFFu8; 600 * 2048])).is_err(), "мусор");
        // обрезанный образ: оглавление есть, звука нет
        let audio: Vec<u8> = vec![1; 150 * 9408]; let img = build(&spec3(), &audio);
        assert!(AreaFile::open(Cursor::new(img[..560 * 2048].to_vec()), None).is_err());
        // испорченные звуковые секторы: чтение не падает, вместо них — тишина
        let mut img2 = build(&spec3(), &(0..300 * 9408).map(|i| (i % 7) as u8).collect::<Vec<_>>());
        for s in [700usize, 701, 905] { for b in &mut img2[s * 2048..s * 2048 + 2048] { *b = 0xFF; } }
        let mut f = AreaFile::open(Cursor::new(img2), None).unwrap(); let mut all = Vec::new(); f.read_to_end(&mut all).unwrap();
        assert_eq!(all.len() as u64, f.len());
        // случайные байты во всех служебных местах — ни одной паники
        let mut seed = 12345u64; let base = build(&spec3(), &vec![3u8; 300 * 9408]);
        for _ in 0..300 {
            let mut v = base.clone();
            for _ in 0..40 { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); let i = 510 * 2048 + (seed >> 33) as usize % (40 * 2048 + 200 * 2048); if i < v.len() { v[i] = (seed >> 13) as u8; } }
            if let Ok(mut f) = AreaFile::open(Cursor::new(v), None) { let mut b = vec![0u8; 50000]; let _ = f.read(&mut b); let _ = f.seek(SeekFrom::Start(f.len() / 2)); let _ = f.read(&mut b); }
        }
    }
}
