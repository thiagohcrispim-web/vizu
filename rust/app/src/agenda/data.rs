// data.rs - os compromissos: %LOCALAPPDATA%\DesignThumbs\agenda.txt (Clock.inc.h) e a soma com os do Google (AgendaAll).
// Uma linha por evento: "2026-11-06 16:00 d30 a10,5 Reunião" (d = duração em min, a = avisos em min antes, "an" = nenhum;
// linhas antigas sem d/a valem 30 min com avisos de 10 e 5 min).
use crate::gcal;
use std::{cell::RefCell, path::Path};
use vizu_core::{error::{Error, Res}, i18n::{current, month_name, t, Lang}, ical, text::{data_path, hp}, win::now_ms};
use windows::Win32::{Storage::FileSystem::*, System::SystemInformation::GetLocalTime};

pub const ALERT_10: u32 = 1;
pub const ALERT_5: u32 = 2;
pub const ALERT_0: u32 = 4;
/// Minutos por dia. As horas da agenda são as do relógio da parede, em minutos desde 1970.
pub const DAY: i64 = 1440;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub at: i64, pub title: String, pub dur: i32, pub alerts: u32,
    /// Do Google: só leitura.
    pub google: bool, pub all_day: bool,
    /// Continuação de um evento que começou no dia anterior.
    pub cont: bool,
}
impl Item { pub fn day(&self) -> i64 { self.at.div_euclid(DAY) } }
pub fn untitled() -> &'static str { t("(sem título)", "(untitled)", "(sin título)") }

/// Agora: minutos desde 1970 e os segundos.
pub fn now_sec() -> (i64, u32) {
    let n = unsafe { GetLocalTime() };
    (at(n.wYear as i32, n.wMonth as i32, n.wDay as i32, n.wHour as i32, n.wMinute as i32), n.wSecond as u32)
}
pub fn now() -> i64 { now_sec().0 }
pub fn today() -> i64 { now().div_euclid(DAY) }
pub fn at(y: i32, m: i32, d: i32, h: i32, min: i32) -> i64 { ical::civil(y, m, d) * DAY + h as i64 * 60 + min as i64 }
/// "16:05"
pub fn hm(at: i64) -> String { let m = at.rem_euclid(DAY); format!("{:02}:{:02}", m / 60, m % 60) }
/// "06/11"
pub fn dm(day: i64) -> String { let (_, m, d) = ical::from_civil(day); format!("{d:02}/{m:02}") }
/// 0 = domingo.
pub fn dow(day: i64) -> usize { ical::dow(day) as usize }
/// A segunda-feira da semana.
pub fn monday(day: i64) -> i64 { day - (dow(day) as i64 + 6) % 7 }
pub fn week_name(d: usize) -> &'static str {
    let names = match current() {
        Lang::Pt => ["Domingo", "Segunda-feira", "Terça-feira", "Quarta-feira", "Quinta-feira", "Sexta-feira", "Sábado"],
        Lang::En => ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
        Lang::Es => ["Domingo", "Lunes", "Martes", "Miércoles", "Jueves", "Viernes", "Sábado"],
    };
    names[d % 7]
}
/// "QUA"
pub fn week_short(d: usize) -> &'static str {
    let names = match current() {
        Lang::Pt => ["DOM", "SEG", "TER", "QUA", "QUI", "SEX", "SÁB"],
        Lang::En => ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"],
        Lang::Es => ["DOM", "LUN", "MAR", "MIÉ", "JUE", "VIE", "SÁB"],
    };
    names[d % 7]
}
/// "6 de novembro" / "November 6"
pub fn day_text(day: i64) -> String {
    let (_, m, d) = ical::from_civil(day);
    if current() == Lang::En { format!("{} {d}", month_name(m as u32)) } else { format!("{d} de {}", month_name(m as u32)) }
}

// ---------- agenda.txt ----------
/// Número no começo do texto, pulando espaços (como o %d do scanf), e o que vem depois.
pub fn number(s: &str) -> Option<(i32, &str)> {
    let s = s.trim_start();
    let sign = s.starts_with(['-', '+']) as usize;
    let n = sign + s[sign..].bytes().take_while(u8::is_ascii_digit).count();
    s[..n].parse().ok().map(|v| (v, &s[n..]))
}
fn parse_line(line: &str) -> Option<Item> {
    let mut p = line;
    let mut num = |end: Option<char>| -> Option<i32> { let (v, rest) = number(p)?; p = match end { Some(c) => rest.strip_prefix(c)?, None => rest }; Some(v) };
    let (y, m, d, h, mi) = (num(Some('-'))?, num(Some('-'))?, num(None)?, num(Some(':'))?, num(None)?);
    // Data impossível escrita à mão: vai para a data válida mais perto, em vez de sumir do arquivo na próxima gravação.
    let (y, m) = (y.clamp(1601, 9999), m.clamp(1, 12));
    let mut a = Item { at: at(y, m, d.clamp(1, ical::days_in(y, m)), h.clamp(0, 23), mi.clamp(0, 59)), title: String::new(), dur: 30, alerts: ALERT_10 | ALERT_5, google: false, all_day: false, cont: false };
    p = p.trim_start();
    for _ in 0..2 { // partes opcionais
        if let Some((v, rest)) = p.strip_prefix('d').and_then(number) { a.dur = v.clamp(5, 600); p = rest.trim_start(); }
        else if let Some(rest) = p.strip_prefix('a').filter(|r| r.starts_with(|c: char| c.is_ascii_digit()) || *r == "n" || r.starts_with("n ")) {
            a.alerts = 0;
            p = rest.strip_prefix('n').unwrap_or(rest);
            while p.starts_with(|c: char| c.is_ascii_digit()) {
                let (v, rest) = number(p).unwrap_or((-1, p.trim_start_matches(|c: char| c.is_ascii_digit())));
                a.alerts |= match v { 10 => ALERT_10, 5 => ALERT_5, 0 => ALERT_0, _ => 0 };
                p = rest.strip_prefix(',').unwrap_or(rest);
            }
            p = p.trim_start_matches(' ');
        }
    }
    a.title = if p.is_empty() { untitled().into() } else { p.into() };
    Some(a)
}
fn format_line(a: &Item) -> String {
    let al: Vec<&str> = [(ALERT_10, "10"), (ALERT_5, "5"), (ALERT_0, "0")].into_iter().filter(|(b, _)| a.alerts & b != 0).map(|(_, s)| s).collect();
    let (y, m, d) = ical::from_civil(a.day());
    format!("{y:04}-{m:02}-{d:02} {} d{} a{} {}\r\n", hm(a.at), a.dur, if al.is_empty() { "n".into() } else { al.join(",") }, a.title)
}
/// Texto salvo por outro programa também abre: UTF-8 com ou sem BOM, e o "Unicode" antigo do Bloco de Notas.
fn decode(b: &[u8]) -> String {
    match b { [0xFF, 0xFE, rest @ ..] => String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()), _ => String::from_utf8_lossy(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)).into_owned() }
}
fn file() -> Res<std::path::PathBuf> { data_path("agenda.txt").ok_or_else(|| Error::msg("LOCALAPPDATA")) }
/// Sem o arquivo, a lista é vazia. Erro = ele existe e não abriu: quem for gravar precisa parar, senão apagaria tudo.
pub fn load() -> Res<Vec<Item>> { load_from(&file()?) }
fn load_from(p: &Path) -> Res<Vec<Item>> {
    match std::fs::read(p) {
        Ok(b) => Ok(decode(&b).lines().filter_map(parse_line).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}
/// Grava num arquivo temporário e troca no fim: uma falha no meio não apaga a agenda antiga. Os do Google nunca são gravados.
pub fn save(v: &[Item]) -> Res<()> { save_to(&file()?, v) }
fn save_to(p: &Path, v: &[Item]) -> Res<()> {
    let text = v.iter().filter(|a| !a.google).fold(String::from("\u{FEFF}"), |s, a| s + &format_line(a));
    replace_file(p, text.as_bytes())
}
/// Grava ao lado (".tmp") e troca no fim.
pub fn replace_file(p: &Path, data: &[u8]) -> Res<()> {
    let mut tmp = p.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    let r = std::fs::write(&tmp, data).map_err(Error::from).and_then(|()| unsafe { MoveFileExW(&hp(&tmp), &hp(p), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }.map_err(Error::from));
    if r.is_err() { let _ = std::fs::remove_file(&tmp); }
    r
}

/// Os seus compromissos primeiro (na ordem do arquivo, para editar pelo índice) e depois os do Google em [day, day + days).
pub fn all(day: i64, days: i64) -> Vec<Item> {
    let mut v = load().unwrap_or_default();
    gcal::add_to(&mut v, day * DAY, (day + days) * DAY);
    v
}
/// O próximo que começa em até uma hora, e em quantos minutos. Relê o arquivo no máximo a cada 10 s.
pub fn next() -> Option<(Item, i64)> {
    thread_local! { static CACHE: RefCell<(f64, Vec<Item>)> = const { RefCell::new((-1e9, vec![])) }; }
    CACHE.with_borrow_mut(|(read, items)| {
        if now_ms() - *read > 10000.0 { (*items, *read) = (all(today(), 2), now_ms()); }
        next_of(items, now())
    })
}
fn next_of(items: &[Item], now: i64) -> Option<(Item, i64)> {
    items.iter().filter(|a| !a.all_day && !a.cont && (0..=60).contains(&(a.at - now))).min_by_key(|a| a.at).map(|a| (a.clone(), a.at - now))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linhas() {
        let r = parse_line("2026-11-06 16:00 d45 a10,5 Reunião d5").unwrap();
        assert_eq!((hm(r.at), dm(r.day()), r.dur, r.alerts, r.title.as_str(), dow(r.day())), ("16:00".into(), "06/11".into(), 45, 3, "Reunião d5", 5));
        assert_eq!(format_line(&r), "2026-11-06 16:00 d45 a10,5 Reunião d5\r\n");
        let r = parse_line("2026-1-6 9:5 antigo sem partes").unwrap(); // "a" seguido de letra é título
        assert_eq!((hm(r.at), r.dur, r.alerts, r.title.as_str()), ("09:05".into(), 30, 3, "antigo sem partes"));
        let r = parse_line("2026-01-06 09:05 an d9999 x").unwrap();
        assert_eq!((r.dur, r.alerts, r.title.as_str()), (600, 0, "x"));
        assert_eq!(parse_line("2026-01-06 09:05 a0,7 z").map(|r| (r.alerts, r.title)), Some((ALERT_0, "z".into())));
        assert_eq!(parse_line("2026-01-06 09:05 a99999999999999999999 z").map(|r| (r.alerts, r.title)), Some((0, "z".into())));
        assert_eq!(parse_line("2026-02-31 99:99 torto").map(|r| (dm(r.day()), hm(r.at))), Some(("28/02".into(), "23:59".into())));
        for bad in ["", "oi", "2026-01-06", "2026-01-06 09", "2026-99999999999-1 1:1 x", "-", "a\0b"] { assert!(parse_line(bad).is_none(), "{bad}"); }
    }
    #[test]
    fn grava_troca_e_le() {
        let d = vizu_core::text::temp_dir().join(format!("vizu-agenda-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("agenda.txt");
        assert!(load_from(&p).unwrap().is_empty());
        let mut v: Vec<Item> = ["2026-11-06 16:00 d30 a10,5 Café ☕", "2026-11-07 08:00 d60 an Dentista"].iter().filter_map(|l| parse_line(l)).collect();
        v.push(Item { google: true, ..v[0].clone() });
        save_to(&p, &v).unwrap();
        assert!(std::fs::read(&p).unwrap().starts_with(b"\xEF\xBB\xBF2026-11-06") && !d.join("agenda.txt.tmp").exists());
        assert_eq!(load_from(&p).unwrap(), v[..2]);
        let utf16: Vec<u8> = "\u{FEFF}2026-11-06 16:00 d30 a10,5 Café ☕\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::write(&p, utf16).unwrap();
        assert_eq!(load_from(&p).unwrap(), v[..1]);
        assert!(load_from(&d).is_err(), "existe e não abre: não pode parecer vazia");
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn proximo() {
        let mk = |at, all_day, cont| Item { at, title: String::new(), dur: 30, alerts: 3, google: false, all_day, cont };
        let v = [mk(1061, false, false), mk(1050, false, false), mk(1010, true, false), mk(1005, false, true), mk(999, false, false)];
        assert_eq!(next_of(&v, 1000).map(|n| n.1), Some(50));
        assert_eq!(next_of(&v[..1], 1000), None);
        assert_eq!(next_of(&v, 1061).map(|n| n.1), Some(0));
        assert_eq!((monday(today()) + 7 > today(), dow(monday(today()))), (true, 1));
    }
}
