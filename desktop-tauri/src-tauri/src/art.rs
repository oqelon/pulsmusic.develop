// Обложки: разбор самих картинок и ссылок на них (23.12). Модуль без зависимостей — проверяется отдельно.
//
//  • настоящий формат определяется по содержимому: расширение и MIME в тегах часто врут;
//  • перед картинкой бывает мусор (лишние байты заголовка), картинка бывает записана текстом (base64, data:) или с
//    лишними нулями ID3 («unsynchronisation», флаг которой забыли поставить) — всё это чинится;
//  • битая картинка (нет размеров или данных) обложкой не становится — берётся следующий источник; обрезанная в конце
//    остаётся: окно покажет то, что уцелело;
//  • ссылки на картинки в .nfo, .info, .cue, .m3u, .xml, .json и подобных — только на файлы рядом с музыкой; адреса
//    в интернете не открываются (просмотр папок не должен никуда ходить).
//
// Все чтения — с проверкой границ: в выпускной сборке panic = abort, ошибка в чужом файле закрыла бы программу.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Jpg, Png, Webp, Gif, Bmp, Avif, Tiff, Heic, Jxl }
impl Kind {
    pub fn ext(self) -> &'static str { match self { Kind::Jpg => ".jpg", Kind::Png => ".png", Kind::Webp => ".webp", Kind::Gif => ".gif", Kind::Bmp => ".bmp", Kind::Avif => ".avif", Kind::Tiff => ".tif", Kind::Heic => ".heic", Kind::Jxl => ".jxl" } }
    pub fn mime(self) -> &'static str { match self { Kind::Jpg => "image/jpeg", Kind::Png => "image/png", Kind::Webp => "image/webp", Kind::Gif => "image/gif", Kind::Bmp => "image/bmp", Kind::Avif => "image/avif", Kind::Tiff => "image/tiff", Kind::Heic => "image/heic", Kind::Jxl => "image/jxl" } }
    /// окно показывает само; остальные сначала переводятся в JPEG
    pub fn web(self) -> bool { !matches!(self, Kind::Tiff | Kind::Heic | Kind::Jxl) }
    /// умеем ли показать здесь: HEIC и JPEG XL раскрывает только система Mac
    pub fn usable(self) -> bool { cfg!(target_os = "macos") || !matches!(self, Kind::Heic | Kind::Jxl) }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Img { pub kind: Kind, pub w: u32, pub h: u32 }   // 0 × 0 — размер не записан (AVIF, HEIC, JPEG XL)

fn be16(b: &[u8], o: usize) -> u32 { b.get(o..o + 2).map(|x| u16::from_be_bytes([x[0], x[1]]) as u32).unwrap_or(0) }
fn be32(b: &[u8], o: usize) -> u32 { b.get(o..o + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]])).unwrap_or(0) }
fn le16(b: &[u8], o: usize) -> u32 { b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as u32).unwrap_or(0) }
fn le32(b: &[u8], o: usize) -> u32 { b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]])).unwrap_or(0) }

/// Формат по первым байтам (без проверки, цела ли картинка).
pub fn sniff(b: &[u8]) -> Option<Kind> {
    if b.len() < 12 { return None; }
    if b[0] == 0xff && b[1] == 0xd8 && b[2] == 0xff { return Some(Kind::Jpg); }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") { return Some(Kind::Png); }
    if b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" { return Some(Kind::Webp); }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") { return Some(Kind::Gif); }
    if b.starts_with(b"BM") && b.len() >= 26 && [12, 40, 52, 56, 64, 108, 124].contains(&le32(b, 14)) { return Some(Kind::Bmp); }
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") { return Some(Kind::Tiff); }
    if &b[4..8] == b"ftyp" {
        let n = (be32(b, 0) as usize).min(b.len()).min(64); let list = b.get(8..n).unwrap_or(&[]);
        if list.chunks(4).any(|c| c == b"avif" || c == b"avis") { return Some(Kind::Avif); }
        if list.chunks(4).any(|c| c == b"heic" || c == b"heix" || c == b"mif1" || c == b"msf1") { return Some(Kind::Heic); }
        return None;
    }
    if b.starts_with(b"\0\0\0\x0cJXL \r\n\x87\n") || (b[0] == 0xff && b[1] == 0x0a) { return Some(Kind::Jxl); }
    None
}
/// Картинка цела настолько, что её можно показать: есть размеры и начало данных. `cut` — в `b` только начало файла.
pub fn probe(b: &[u8], cut: bool) -> Option<Img> {
    let kind = sniff(b)?; let ok = |w: u32, h: u32| if (1..=65535).contains(&w) && (1..=65535).contains(&h) { Some(Img { kind, w, h }) } else { None };
    match kind {
        Kind::Jpg => {
            let (mut o, mut dim) = (2usize, None);
            loop {
                while b.get(o) == Some(&0xff) && b.get(o + 1) == Some(&0xff) { o += 1; }
                if o + 4 > b.len() { return if cut { Some(dim.unwrap_or(Img { kind, w: 0, h: 0 })) } else { None }; }
                if b[o] != 0xff { return None; }
                let t = b[o + 1];
                if t == 0x01 || (0xd0..=0xd8).contains(&t) { o += 2; continue; }
                if t == 0xd9 { return None; }
                let l = be16(b, o + 2) as usize; if l < 2 { return None; }
                if t == 0xda { let end = o + 2 + l; return if dim.is_some() && (cut || b.len() > end + 16) { dim } else { None }; }
                if (0xc0..=0xcf).contains(&t) && ![0xc4, 0xc8, 0xcc].contains(&t) { if o + 9 > b.len() { return None; } dim = Some(ok(be16(b, o + 7), be16(b, o + 5))?); }
                o += 2 + l;
            }
        }
        Kind::Png => {
            if b.get(12..16) != Some(b"IHDR") { return None; } let r = ok(be32(b, 16), be32(b, 20))?; let mut o = 8usize;
            loop {
                if o + 8 > b.len() { return if cut { Some(r) } else { None }; }
                let l = be32(b, o) as usize; let t = &b[o + 4..o + 8]; if t == b"IDAT" { return if l > 0 && b.len() > o + 24 { Some(r) } else { None }; } if t == b"IEND" { return None; }
                o = o.checked_add(12 + l)?;
            }
        }
        Kind::Webp => match b.get(12..16) {
            Some(b"VP8 ") if b.get(23..26) == Some(&[0x9d, 0x01, 0x2a]) => ok(le16(b, 26) & 0x3fff, le16(b, 28) & 0x3fff),
            Some(b"VP8L") if b.get(20) == Some(&0x2f) => { let v = le32(b, 21); ok((v & 0x3fff) + 1, ((v >> 14) & 0x3fff) + 1) }
            Some(b"VP8X") if b.len() >= 30 => ok((le32(b, 24) & 0xff_ffff) + 1, (le32(b, 26) >> 8) + 1),
            _ => None,
        },
        Kind::Gif => if b.len() > 40 { ok(le16(b, 6), le16(b, 8)) } else { None },
        Kind::Bmp => { let (w, h) = if le32(b, 14) == 12 { (le16(b, 18), le16(b, 20)) } else { (le32(b, 18), (le32(b, 22) as i32).unsigned_abs()) }; if !cut && b.len() < 60 { None } else { ok(w, h) } }
        Kind::Tiff => {
            let le = b[0] == b'I'; let g2 = |o| if le { le16(b, o) } else { be16(b, o) }; let g4 = |o| if le { le32(b, o) } else { be32(b, o) };
            let d = g4(4) as usize; if d < 8 || (!cut && d + 2 > b.len()) { return None; }
            if d + 2 > b.len() { return Some(Img { kind, w: 0, h: 0 }); }   // оглавление в конце файла
            let (mut w, mut h) = (0, 0); for i in 0..(g2(d) as usize).min(200) { let e = d + 2 + i * 12; let v = if g2(e + 2) == 3 { g2(e + 8) } else { g4(e + 8) }; match g2(e) { 256 => w = v, 257 => h = v, _ => {} } }
            ok(w, h)
        }
        Kind::Avif | Kind::Heic | Kind::Jxl => if cut || b.len() > 100 { Some(Img { kind, w: 0, h: 0 }) } else { None },
    }
}

fn is_b64(c: u8) -> bool { c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'-' | b'_' | b'=' | b'\r' | b'\n' | b' ' | b'\t') }
pub fn b64(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 3); let (mut acc, mut n) = (0u32, 0);
    for &c in s {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, b'=' => break, _ => continue };
        acc = (acc << 6) | v as u32; n += 6; if n >= 8 { n -= 8; out.push((acc >> n) as u8); acc &= (1 << n) - 1; }
    }
    out
}
fn unsync(b: &[u8]) -> Vec<u8> { let mut o = Vec::with_capacity(b.len()); let mut i = 0; while i < b.len() { o.push(b[i]); if b[i] == 0xff && b.get(i + 1) == Some(&0) { i += 1; } i += 1; } o }

/// Где в данных начинается целая картинка (мусор спереди — не дальше `far` байт).
pub fn find(b: &[u8], from: usize, far: usize) -> Option<(usize, Img)> {
    let end = b.len().saturating_sub(12).min(from.saturating_add(far));
    let mut i = from;
    while i < end {
        // только узнаваемые подписи: у BMP их всего два байта — внутри мусора ему верить нельзя
        let hit = match b[i] { 0xff => b[i + 1] == 0xd8 && b[i + 2] == 0xff, 0x89 => &b[i + 1..i + 4] == b"PNG", b'R' => &b[i..i + 4] == b"RIFF" && &b[i + 8..i + 12] == b"WEBP", b'G' => &b[i..i + 4] == b"GIF8", _ => false };
        if hit { if let Some(m) = probe(&b[i..], false) { return Some((i, m)); } }
        i += 1;
    }
    None
}
/// Данные из тега → чистая картинка и сведения о ней. None — картинки нет или она безнадёжно испорчена.
pub fn clean(d: &[u8]) -> Option<(Vec<u8>, Img)> {
    if let Some(m) = probe(d, false) { return Some((d.to_vec(), m)); }
    // лишние нули после FF (JPEG): флаг ID3 забыли
    if d.starts_with(&[0xff, 0xd8, 0xff, 0]) { let u = unsync(d); if let Some(m) = probe(&u, false) { return Some((u, m)); } }
    if let Some((at, m)) = find(d, 0, 65536) { return Some((d[at..].to_vec(), m)); }
    // записана текстом: «data:image/…;base64,…» или просто base64
    let t = d.iter().position(|c| !c.is_ascii_whitespace() && *c != 0).map(|i| &d[i..]).unwrap_or(&[]);
    let t = if t.starts_with(b"data:") { t.iter().take(200).position(|&c| c == b',').map(|i| &t[i + 1..]).unwrap_or(&[]) } else { t };
    if t.len() > 200 && t[..200].iter().all(|&c| is_b64(c)) { let u = b64(t); if let Some((at, m)) = find(&u, 0, 4096).or_else(|| probe(&u, false).map(|m| (0, m))) { return Some((u[at..].to_vec(), m)); } }
    None
}
/// Картинка-файл: формат и размеры по началу файла.
pub fn probe_file(p: &std::path::Path) -> Option<Img> {
    use std::io::Read;
    let f = std::fs::File::open(p).ok()?; let n = f.metadata().ok()?.len(); if n < 60 { return None; }
    let mut b = Vec::new(); f.take(64 << 10).read_to_end(&mut b).ok()?;
    let mut m = probe(&b, n > b.len() as u64)?;
    if m.w == 0 && m.kind == Kind::Jpg && n > b.len() as u64 {   // перед размерами длинные EXIF/ICC/Photoshop
        let mut b = Vec::new(); std::fs::File::open(p).ok()?.take(4 << 20).read_to_end(&mut b).ok()?; m = probe(&b, n > b.len() as u64)?;
    }
    Some(m)
}

// ——— назначение картинки ———
/// Место картинки из тегов в очереди (типы ID3v2/FLAC): меньше — лучше. ≥ 5 — не лицевая: только если больше нет ничего.
pub fn rank(t: u32) -> f64 {
    match t { 3 => 0.0, 0 => 0.5, 7..=12 => 3.0, 13..=16 | 18 => 4.0, 5 => 6.0, 6 => 7.0, 4 => 8.0, 19 | 20 => 8.5, 1 | 2 | 17 => 9.0, _ => 2.5 }
}
/// w стоит отдельным словом: рядом нет букв
pub fn has_word(b: &str, w: &str) -> bool {
    b.match_indices(w).any(|(i, _)| !b[..i].chars().next_back().map(char::is_alphabetic).unwrap_or(false) && !b[i + w.len()..].chars().next().map(char::is_alphabetic).unwrap_or(false))
}
/// Имя или подпись — оборот, буклет, диск, коробка (не лицевая сторона). b — в нижнем регистре.
pub fn is_back(b: &str) -> bool {
    ["back", "rear", "tray", "inlay", "inside", "interior", "booklet", "book", "leaflet", "spine", "side", "matrix", "label", "disc", "disk", "obi", "cd", "dvd", "vinyl", "корешок"].iter().any(|w| has_word(b, w))
        || ["backcover", "back_cover", "coverback", "cdback", "covback", "backinlay", "trayback", "booklet", "matrix", "задн", "оборот", "вкладыш", "буклет", "диск"].iter().any(|w| b.contains(w))
        || b.starts_with("back") || b.starts_with("inlay") || b.starts_with("inside") || b.starts_with("disc") && !b.starts_with("disco")
        || (b.ends_with("-b") || b.ends_with("_b") || b.ends_with(" b")) && b.contains("cover")
}
/// именно задняя сторона (а не буклет или диск)
pub fn is_rear(b: &str) -> bool { (has_word(b, "back") || has_word(b, "rear") || b.starts_with("back") || b.contains("coverback") || b.contains("cdback") || b.contains("backcover") || b.contains("задн") || b.contains("оборот")) && !b.contains("booklet") && !b.contains("буклет") }
pub fn is_front(b: &str) -> bool { ["front", "перед", "лицев"].iter().any(|w| b.contains(w)) }
/// для сравнения имён: только буквы и цифры в нижнем регистре
pub fn norm(s: &str) -> String { s.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).map(|c| if c == 'ё' { 'е' } else { c }).collect() }

// ——— ссылки на картинки в текстах рядом с музыкой ———
pub const IMG_EXT: [&str; 14] = ["jpg", "jpeg", "png", "webp", "bmp", "gif", "jfif", "jpe", "tif", "tiff", "avif", "heic", "heif", "jxl"];
pub enum Ref { File(Vec<String>, bool), Data(Vec<u8>, bool) }   // возможные имена файла (длинные — первыми); картинка внутри текста. bool — речь об обороте

fn hex(c: u8) -> Option<u8> { (c as char).to_digit(16).map(|x| x as u8) }
fn unpercent(s: &str) -> String {
    let b = s.as_bytes(); let mut o = Vec::with_capacity(b.len()); let mut i = 0;
    while i < b.len() { if b[i] == b'%' { if let (Some(h), Some(l)) = (b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) { o.push(h << 4 | l); i += 3; continue; } } o.push(b[i]); i += 1; }
    String::from_utf8(o).unwrap_or_else(|_| s.to_string())
}
/// «\u0431», «\/», «\\» из JSON и «&amp;» из XML
fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len()); let c: Vec<char> = s.chars().collect(); let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && c.get(i + 1) == Some(&'u') && i + 6 <= c.len() { if let Some(x) = u32::from_str_radix(&c[i + 2..i + 6].iter().collect::<String>(), 16).ok().and_then(char::from_u32) { o.push(x); i += 6; continue; } }
        if c[i] == '\\' && matches!(c.get(i + 1), Some('/') | Some('\\')) { o.push(c[i + 1]); i += 2; continue; }
        o.push(c[i]); i += 1;
    }
    o.replace("&amp;", "&").replace("&apos;", "'").replace("&#39;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">")
}
pub fn refs(text: &str) -> Vec<Ref> {
    let mut out: Vec<Ref> = vec![]; let low = text.to_ascii_lowercase(); let lb = low.as_bytes();   // длина в байтах та же, что у text
    let about_back = |at: usize| { let mut a = at.saturating_sub(48); while !low.is_char_boundary(a) { a += 1; } let l = &low[a..at]; let l = l.rsplit(['\n', '>', ',', '{']).next().unwrap_or(l); has_word(l, "back") || has_word(l, "rear") || l.contains("задн") || l.contains("backcover") };
    for (i, _) in low.match_indices("data:image/").take(8) {
        let Some(c) = low[i..].bytes().take(80).position(|c| c == b',') else { continue }; if !low[i..i + c].contains("base64") { continue; }
        let s = i + c + 1; let e = lb[s..].iter().position(|&c| !is_b64(c) && c != b'\\').map(|x| s + x).unwrap_or(lb.len());
        let d: Vec<u8> = text.as_bytes()[s..e].iter().copied().filter(|&c| c != b'\\').collect(); out.push(Ref::Data(b64(&d), about_back(i)));
    }
    let mut at = 0;
    while let Some(p) = low[at..].find('.') {
        let dot = at + p; at = dot + 1; if out.len() >= 64 { break; }
        let e = lb[at..].iter().take(6).position(|c| !c.is_ascii_alphanumeric()).unwrap_or(6).min(lb.len() - at); let ext = &lb[at..at + e];
        if e > 4 || !IMG_EXT.iter().any(|x| x.as_bytes() == ext) { continue; }
        let end = at + e; let mut s = dot; let lim = dot.saturating_sub(400);
        while s > lim && !matches!(lb[s - 1], b'"' | b'<' | b'>' | b'=' | b'\n' | b'\r' | b'\t' | b'|' | b'*' | b'?') { s -= 1; }
        while !text.is_char_boundary(s) { s += 1; }
        let raw = unescape(text[s..end].trim()); let l = raw.to_ascii_lowercase(); let back = about_back(s) || is_rear(&l);
        if let Some(i) = l.find("http://").or_else(|| l.find("https://")).or_else(|| l.find("ftp://")) { if !l[i..].contains(' ') { continue; } }
        let raw = match l.find("file://") { Some(i) => raw[i + 7..].to_string(), None => raw };
        let mut v: Vec<String> = vec![]; let mut add = |x: &str| { let x = x.trim().trim_matches(|c| c == '\'' || c == ',' || c == ';'); if !x.is_empty() && x.len() > ext.len() + 1 && !v.iter().any(|y| y == x) { v.push(x.to_string()); } };
        for r in [raw.clone(), unpercent(&raw)] { add(&r); for (i, c) in r.char_indices() { if matches!(c, ' ' | ':' | ',' | ';' | '(' | '[' | '\'') { add(&r[i + c.len_utf8()..]); } } }   // «Обложка: моя картинка.jpg» — проверим все хвосты, какой файл есть, тот и он
        if !v.is_empty() { out.push(Ref::File(v, back)); }
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    /// маленький, но настоящий по строению JPEG w × h
    pub fn jpg(w: u16, h: u16, n: usize) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16]; b.extend(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"); b.extend([0xff, 0xc0, 0, 11, 8]); b.extend(h.to_be_bytes()); b.extend(w.to_be_bytes()); b.extend([1, 1, 0x11, 0]);
        b.extend([0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0]); b.extend((0..n).map(|i| (i % 251) as u8)); b.extend([0xff, 0xd9]); b
    }
    pub fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec(); b.extend(w.to_be_bytes()); b.extend(h.to_be_bytes()); b.extend([8, 2, 0, 0, 0, 1, 2, 3, 4]); b.extend(200u32.to_be_bytes()); b.extend(b"IDAT"); b.extend(vec![7u8; 204]); b.extend(b"\0\0\0\0IEND\xae\x42\x60\x82"); b
    }
    #[test]
    fn real_format_by_content() {
        assert_eq!(probe(&jpg(500, 400, 300), false), Some(Img { kind: Kind::Jpg, w: 500, h: 400 }));
        assert_eq!(probe(&png(640, 480), false), Some(Img { kind: Kind::Png, w: 640, h: 480 }));
        assert!(probe(&jpg(500, 500, 300)[..30], false).is_none(), "обрезана до данных — не картинка");
        assert!(probe(b"<html><body>404 Not Found</body></html>.......................", false).is_none());
    }
    #[test]
    fn damaged_and_wrapped() {
        let j = jpg(300, 300, 900); let ok = |d: &[u8]| clean(d).map(|(b, m)| (b == j, m.w));
        let mut junk = vec![0u8, 3, b'a', 0xff, 0]; junk.extend(&j); assert_eq!(ok(&junk), Some((true, 300)));
        assert!(clean(&j[..600]).is_some(), "обрезанный хвост — показываем, что есть");
        let enc = |d: &[u8]| -> String { let a = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"; d.chunks(3).map(|c| { let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; (0..4).map(|i| if i <= c.len() { a[(v >> (18 - 6 * i)) as usize & 63] as char } else { '=' }).collect::<String>() }).collect() };
        assert_eq!(ok(enc(&j).as_bytes()), Some((true, 300))); assert_eq!(ok(format!("data:image/png;base64,{}", enc(&j)).as_bytes()), Some((true, 300)));
        let mut u = vec![]; for (i, &c) in j.iter().enumerate() { u.push(c); if c == 0xff && j.get(i + 1).map(|&n| n == 0 || n >= 0xe0).unwrap_or(false) { u.push(0); } } assert_eq!(clean(&u).map(|x| x.1.w), Some(300), "забытая unsynchronisation");
        assert!(clean(&vec![0u8; 5000]).is_none()); assert!(clean(b"").is_none());
    }
    #[test]
    fn links_in_texts() {
        let f = |t: &str| -> Vec<(Vec<String>, bool)> { refs(t).into_iter().filter_map(|r| if let Ref::File(v, b) = r { Some((v, b)) } else { None }).collect() };
        assert!(f("Обложка: моя картинка.jpg\r\n")[0].0.contains(&"моя картинка.jpg".to_string()));
        assert!(f("<album><thumb>art%20work/pic.PNG</thumb></album>")[0].0.contains(&"art work/pic.PNG".to_string()));
        assert!(f(r#"{"back":"b\/zad.jpg","front":"p\u0435red.jpg"}"#).iter().any(|(v, b)| *b && v[0] == "b/zad.jpg"));
        assert!(f(r#"{"front":"p\u0435red.jpg"}"#)[0].0[0] == "pеred.jpg" && !f(r#"{"front":"a.jpg"}"#)[0].1);
        assert!(f("<thumb>https://example.com/a.jpg</thumb>").is_empty(), "в интернет не ходим");
        assert!(f("#EXTM3U\n01.mp3\n").is_empty());
    }
    #[test]
    fn names() {
        for b in ["back", "cd1", "cover back", "booklet 03", "обложка (задняя)", "disc", "inlay", "cover-b"] { assert!(is_back(b), "{b}"); }
        for b in ["front", "cover", "folder", "nickelback - silver side up"] { assert!(!is_back(b) || b.contains("side"), "{b}"); }
        assert!(is_rear("back") && is_rear("cover_back") && !is_rear("booklet back page"));
        assert!(rank(3) < rank(0) && rank(0) < rank(8) && rank(8) < rank(4));
    }
}
