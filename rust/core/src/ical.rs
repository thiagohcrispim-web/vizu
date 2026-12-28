//! Lê calendário iCal (RFC 5545), sem Windows nem internet: o app/gcal.rs baixa, aqui ficam as regras. Fonte: Ical.h. Dono: B.
//! Horas são segundos desde 1970: "parede" = o que o relógio do lugar mostra; "utc" = o instante.
//! O arquivo vem da internet: nada aqui confia nele. Os limites são os do C++; as contas que ele deixava estourar saturam.
use crate::error::Res;
use std::{borrow::Cow, collections::{HashMap, HashSet}};

pub const DAY: i64 = 86400;
/// 20 MB de arquivo.
pub const MAX_FEED: usize = 20 << 20;
/// Compromissos na janela pedida.
pub const MAX_OUT: usize = 50000;
const MAX_DUR: i64 = 400_000_000_000; // uns 12 mil anos: ainda cabe no FILETIME depois de somada

// ---------- link ----------
pub const HOST: &str = "calendar.google.com";
/// Só o endereço iCal do Google por https: devolve o caminho. Ok(None) = link que não serve.
pub fn link_path(link: &str) -> Res<Option<String>> { Ok(path_of(link)) }
fn path_of(link: &str) -> Option<String> {
    let link = link.trim_matches(|c| " \t\r\n\"<>".contains(c));
    let head = format!("https://{HOST}");
    if link.len() > 2000 || link.len() <= head.len() || !link.is_ascii() || !link[..head.len()].eq_ignore_ascii_case(&head) { return None; }
    let path = &link[head.len()..];
    if path.bytes().any(|c| c <= 32 || c >= 127 || c == b'\\' || c == b'#') { return None; }
    let bare = path.split('?').next()?;
    (bare.starts_with("/calendar/ical/") && bare.ends_with(".ics")).then(|| path.to_string())
}

// ---------- datas ----------
pub fn day_of(t: i64) -> i64 { t.div_euclid(DAY) }
/// Dias desde 1970-01-01.
pub fn civil(y: i32, m: i32, d: i32) -> i64 {
    let (y, m, d) = (y as i64 - (m <= 2) as i64, m as i64, d as i64);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
/// (ano, mês, dia)
pub fn from_civil(z: i64) -> (i32, i32, i32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((yoe + era * 400 + (m <= 2) as i64) as i32, m as i32, (doy - (153 * mp + 2) / 5 + 1) as i32)
}
pub fn days_in(y: i32, m: i32) -> i32 { if m == 2 { 28 + ((y % 4 == 0 && y % 100 != 0) || y % 400 == 0) as i32 } else { 30 + ((m + m / 8) & 1) } }
/// 0 = domingo.
pub fn dow(day: i64) -> i32 { (day + 4).rem_euclid(7) as i32 }

// ---------- repetição (RRULE) ----------
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Freq { #[default] None, Daily, Weekly, Monthly, Yearly }
#[derive(Debug, Clone)]
struct Rule {
    freq: Freq, interval: i64, count: i32, wkst: i32,
    until: Option<When>,
    month: Vec<i32>, mday: Vec<i32>, setpos: Vec<i32>,
    /// (ordem (0 = todas), dia da semana)
    wday: Vec<(i32, i32)>,
}
impl Default for Rule { fn default() -> Self { Self { freq: Freq::None, interval: 1, count: 0, wkst: 1, until: None, month: vec![], mday: vec![], setpos: vec![], wday: vec![] } } }

// ---------- fuso (VTIMEZONE) ----------
#[derive(Debug, Clone, Copy)]
struct Shift { at: i64, from: i32, to: i32 } // `at`: hora de parede anterior à mudança
#[derive(Debug, Clone, Default)]
struct Zone { id: Vec<u8>, shifts: Vec<Shift>, /** Até que hora de parede vale o fuso anterior a cada mudança; nunca diminui. */ until: Vec<i64> }
impl Zone {
    fn close(&mut self) {
        self.shifts.sort_by_key(|s| s.at);
        let mut top = i64::MIN;
        self.until = self.shifts.iter().map(|s| { top = top.max(s.at + (s.to - s.from).max(0) as i64); top }).collect();
    }
    // Hora que não existe (o relógio pula) vale pelo fuso de antes; hora que se repete vale a primeira vez.
    fn to_utc(&self, wall: i64) -> i64 {
        let Some(first) = self.shifts.first() else { return wall };
        let n = self.until.partition_point(|u| *u <= wall);
        wall - if n == 0 { first.from } else { self.shifts[n - 1].to } as i64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind { Date, Floating, Utc, Zone(usize) }
#[derive(Debug, Clone, Copy)]
struct When { kind: Kind, t: i64 }

#[derive(Debug, Clone, Default)]
struct Event {
    uid: Vec<u8>, title: String,
    start: Option<When>, dur: i64,
    rule: Option<Rule>, cancelled: bool,
    /// RDATE e EXDATE.
    extra: Vec<When>, except: Vec<When>,
    /// RECURRENCE-ID: este compromisso troca um dia da série.
    recur: Option<When>,
    seq: i32,
}
#[derive(Debug, Clone, Default)]
pub struct Feed { events: Vec<Event>, zones: Vec<Zone>, pub ok: bool }
impl Feed { fn utc(&self, w: &When) -> i64 { match w.kind { Kind::Zone(z) => self.zones[z].to_utc(w.t), _ => w.t } } }

// ---------- leitura ----------
struct Line<'a> { name: Vec<u8>, tzid: Option<Vec<u8>>, value: &'a [u8] }
fn upper(s: &[u8]) -> Vec<u8> { s.to_ascii_uppercase() }
fn atoi(s: &[u8]) -> i32 {
    let s = s.trim_ascii_start();
    let (neg, s) = match s.first() { Some(b'-') => (true, &s[1..]), Some(b'+') => (false, &s[1..]), _ => (false, s) };
    let n = s.iter().take_while(|c| c.is_ascii_digit()).fold(0i64, |n, c| (n * 10 + (c - b'0') as i64).min(1 << 31));
    (if neg { -n } else { n }).clamp(i32::MIN as i64, i32::MAX as i64) as i32
}
/// NOME;PARAM="valor":conteúdo
fn parse_line(s: &[u8]) -> Option<Line<'_>> {
    let mut i = s.iter().position(|c| matches!(c, b';' | b':')).filter(|i| *i > 0)?;
    let mut l = Line { name: upper(&s[..i]), tzid: None, value: &[] };
    while s.get(i) == Some(&b';') {
        let eq = i + s[i..].iter().position(|c| *c == b'=')?;
        let tz = s[i + 1..eq].eq_ignore_ascii_case(b"TZID") && l.tzid.is_none(); // só este parâmetro interessa
        let (mut val, mut quoted) = (vec![], false);
        i = eq + 1;
        while i < s.len() && (quoted || !matches!(s[i], b';' | b':')) {
            if s[i] == b'"' { quoted = !quoted; } else if tz { val.push(s[i]); }
            i += 1;
        }
        if tz { l.tzid = Some(val); }
    }
    if s.get(i) != Some(&b':') { return None; }
    l.value = &s[i + 1..];
    Some(l)
}
/// Tira os escapes e deixa numa linha só, com até 300 bytes sem cortar letra no meio.
fn plain(v: &[u8]) -> String {
    let (mut r, mut it) = (Vec::with_capacity(v.len().min(301)), v.iter().copied().peekable());
    while let Some(mut c) = it.next() {
        if c == b'\\' { if let Some(n) = it.next() { c = if matches!(n, b'n' | b'N') { b' ' } else { n }; } }
        if c < 32 || c == 127 { c = b' '; }
        if c != b' ' || r.last().is_some_and(|l| *l != b' ') { r.push(c); }
    }
    if r.last() == Some(&b' ') { r.pop(); }
    if r.len() > 300 { let mut n = 300; while n > 0 && r[n] & 0xC0 == 0x80 { n -= 1; } r.truncate(n); }
    String::from_utf8_lossy(&r).into_owned()
}
fn digits(s: &[u8], at: usize, n: usize) -> Option<i32> {
    s.get(at..at + n)?.iter().try_fold(0, |v, c| c.is_ascii_digit().then(|| v * 10 + (c - b'0') as i32))
}
fn parse_when(v: &[u8], tzid: Option<&[u8]>, zones: &HashMap<Vec<u8>, usize>) -> Option<When> {
    let (y, mo, d) = (digits(v, 0, 4)?, digits(v, 4, 2)?, digits(v, 6, 2)?);
    if !(1601..=9998).contains(&y) || !(1..=12).contains(&mo) || d < 1 || d > days_in(y, mo) { return None; }
    let day = civil(y, mo, d) * DAY;
    if v.len() == 8 { return Some(When { kind: Kind::Date, t: day }); }
    let (h, mi, s) = (digits(v, 9, 2)?, digits(v, 11, 2)?, digits(v, 13, 2)?);
    if v[8] != b'T' || h > 23 || mi > 59 || s > 60 { return None; }
    let kind = if matches!(v.get(15), Some(b'Z' | b'z')) { Kind::Utc }
        else { tzid.and_then(|z| zones.get(z)).map_or(Kind::Floating, |z| Kind::Zone(*z)) }; // fuso que o arquivo não descreve: vale a hora deste PC
    Some(When { kind, t: day + (h * 3600 + mi * 60 + s.min(59)) as i64 })
}
fn parse_whens(l: &Line, zones: &HashMap<Vec<u8>, usize>, out: &mut Vec<When>) {
    out.extend(l.value.split(|c| *c == b',').filter_map(|v| parse_when(v.split(|c| *c == b'/').next()?, l.tzid.as_deref(), zones)));
}
/// P1DT2H30M, P2W
fn parse_duration(v: &[u8]) -> i64 {
    let (mut total, mut n, mut neg) = (0i64, 0i64, false);
    for &c in v {
        if c.is_ascii_digit() { n = (n * 10 + (c - b'0') as i64).min(100_000_000); continue; }
        if c == b'-' { neg = true; }
        total = (total + n * match c { b'W' => 7 * DAY, b'D' => DAY, b'H' => 3600, b'M' => 60, b'S' => 1, _ => 0 }).min(MAX_DUR);
        n = 0;
    }
    if neg { 0 } else { total }
}
/// -0300
fn parse_offset(v: &[u8]) -> i32 {
    let (Some(h), Some(m)) = (digits(v, 1, 2), digits(v, 3, 2)) else { return 0 };
    (if v[0] == b'-' { -1 } else { 1 }) * (h * 3600 + m * 60 + digits(v, 5, 2).unwrap_or(0))
}
/// None = usa algo que não sabemos repetir: fica só a primeira vez, em vez de dias inventados.
fn parse_rule(v: &[u8]) -> Option<Rule> {
    let day = |s: &[u8]| [b"SU", b"MO", b"TU", b"WE", b"TH", b"FR", b"SA"].iter().position(|d| *d == s).map(|i| i as i32);
    fn ints(x: &[u8], lo: i32, hi: i32, out: &mut Vec<i32>) -> Option<()> {
        for s in x.split(|c| *c == b',') { let n = atoi(s); if n == 0 || n < lo || n > hi { return None; } if !out.contains(&n) { out.push(n); } } // repetido não muda nada: a lista fica do tamanho da faixa
        Some(())
    }
    let (mut r, v) = (Rule::default(), upper(v));
    for part in v.split(|c| *c == b';') {
        let Some(eq) = part.iter().position(|c| *c == b'=') else { continue };
        let (k, x) = (&part[..eq], &part[eq + 1..]);
        match k {
            b"FREQ" => r.freq = match x { b"DAILY" => Freq::Daily, b"WEEKLY" => Freq::Weekly, b"MONTHLY" => Freq::Monthly, b"YEARLY" => Freq::Yearly, _ => Freq::None },
            b"INTERVAL" => { r.interval = atoi(x) as i64; if !(1..=10000).contains(&r.interval) { return None; } }
            b"COUNT" => { r.count = atoi(x); if r.count < 1 { return None; } }
            b"UNTIL" => r.until = Some(parse_when(x, None, &HashMap::new())?),
            b"WKST" => r.wkst = day(x)?,
            b"BYMONTH" => ints(x, 1, 12, &mut r.month)?,
            b"BYMONTHDAY" => ints(x, -31, 31, &mut r.mday)?,
            b"BYSETPOS" => ints(x, -366, 366, &mut r.setpos)?,
            b"BYDAY" => for d in x.split(|c| *c == b',') {
                let w = (atoi(d), day(d.get(d.len().checked_sub(2)?..)?)?);
                if !(-53..=53).contains(&w.0) { return None; }
                if !r.wday.contains(&w) { r.wday.push(w); }
            },
            b"BYYEARDAY" | b"BYWEEKNO" => return None,
            b"BYHOUR" | b"BYMINUTE" | b"BYSECOND" if x.contains(&b',') => return None,
            _ => {}
        }
    }
    (r.freq != Freq::None).then_some(r)
}

/// BYDAY com ordem ("2ª terça", "última sexta") dentro de [a, b].
fn nth(wday: &[(i32, i32)], a: i64, b: i64, c: &mut Vec<i64>) {
    for &(n, w) in wday {
        let (first, last) = (a + (w - dow(a) + 7) as i64 % 7, b - (dow(b) - w + 7) as i64 % 7);
        if n == 0 { c.extend((first..=b).step_by(7)); continue; }
        let d = if n > 0 { first + 7 * (n as i64 - 1) } else { last + 7 * (n as i64 + 1) };
        if (a..=b).contains(&d) { c.push(d); }
    }
}
/// Chama f(hora de parede) para cada vez da série, em ordem, até f devolver false ou passar de `last_day`.
/// A primeira vez é sempre o próprio início. `budget` limita o trabalho com arquivos absurdos.
fn each(r: &Rule, start: i64, last_day: i64, budget: &mut i64, mut f: impl FnMut(i64) -> bool) {
    let sd = day_of(start);
    let tod = start - sd * DAY;
    let (sy, sm, sdd) = from_civil(sd);
    let mut count = 1;
    if !f(start) || r.count == 1 { return; }
    let has = |v: &[i32], x: i32| v.is_empty() || v.contains(&x);
    let weekday = |d: i64| r.wday.is_empty() || r.wday.iter().any(|w| w.1 == dow(d));
    let month = |y: i32, m: i32, c: &mut Vec<i64>| {
        let (n, a) = (days_in(y, m), civil(y, m, 1));
        if !r.mday.is_empty() {
            for &x in &r.mday { let d = if x > 0 { x } else { n + 1 + x }; if (1..=n).contains(&d) && weekday(a + d as i64 - 1) { c.push(a + d as i64 - 1); } }
        } else if !r.wday.is_empty() { nth(&r.wday, a, a + n as i64 - 1, c); }
        else if sdd <= n { c.push(a + sdd as i64 - 1); }
    };
    let mut c: Vec<i64> = vec![];
    for n in 0i64.. {
        *budget -= 1;
        if *budget <= 0 { return; }
        c.clear();
        let base = match r.freq {
            Freq::Daily => {
                let base = sd + n * r.interval;
                let (y, m, d) = from_civil(base);
                if has(&r.month, m) && weekday(base) && (has(&r.mday, d) || r.mday.contains(&(d - days_in(y, m) - 1))) { c.push(base); }
                base
            }
            Freq::Weekly => {
                let base = sd - (dow(sd) - r.wkst + 7) as i64 % 7 + 7 * n * r.interval;
                c.extend((base..base + 7).filter(|&d| (if r.wday.is_empty() { dow(d) == dow(sd) } else { weekday(d) }) && has(&r.month, from_civil(d).1)));
                base
            }
            Freq::Monthly => {
                let k = sm as i64 - 1 + n * r.interval;
                let (y, m) = (sy as i64 + k / 12, (k % 12) as i32 + 1);
                if y > 9998 { return; }
                if has(&r.month, m) { month(y as i32, m, &mut c); }
                civil(y as i32, m, 1)
            }
            Freq::Yearly | Freq::None => {
                let y = sy as i64 + n * r.interval;
                if y > 9998 { return; }
                let (y, base) = (y as i32, civil(y as i32, 1, 1));
                if !r.month.is_empty() { for &m in &r.month { month(y, m, &mut c); } }
                else if !r.mday.is_empty() { for m in 1..=12 { month(y, m, &mut c); } }
                else if !r.wday.is_empty() { nth(&r.wday, base, civil(y, 12, 31), &mut c); }
                else { month(y, sm, &mut c); }
                base
            }
        };
        if base > last_day { return; }
        c.sort_unstable();
        c.dedup();
        if !r.setpos.is_empty() {
            let mut pick: Vec<i64> = r.setpos.iter().filter_map(|&p| c.get(usize::try_from(if p > 0 { p as i64 - 1 } else { c.len() as i64 + p as i64 }).ok()?).copied()).collect();
            pick.sort_unstable();
            pick.dedup();
            c = pick;
        }
        for &d in c.iter().filter(|d| **d > sd) {
            if !f(d * DAY + tod) { return; }
            if r.count != 0 { count += 1; if count >= r.count { return; } }
        }
    }
}

/// `raw`: o arquivo como chegou. Feed.ok = é um calendário inteiro.
pub fn parse(raw: &[u8]) -> Feed {
    let mut feed = Feed::default();
    if raw.len() > MAX_FEED { return feed; }
    // linhas dobradas: quebra seguida de espaço continua a anterior (pode cortar uma letra acentuada ao meio)
    let mut lines: Vec<Cow<[u8]>> = vec![];
    for l in raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(raw).split(|c| *c == b'\n') {
        let l = l.strip_suffix(b"\r").unwrap_or(l);
        match (l.first(), lines.last_mut()) {
            (None, _) => {}
            (Some(b' ' | b'\t'), Some(last)) => last.to_mut().extend_from_slice(&l[1..]),
            _ => lines.push(Cow::Borrowed(l)),
        }
    }
    // Sem o começo e o fim não é um calendário inteiro (página de erro ou download cortado).
    if lines.len() < 2 || !lines[0].eq_ignore_ascii_case(b"BEGIN:VCALENDAR") || !lines[lines.len() - 1].eq_ignore_ascii_case(b"END:VCALENDAR") { return feed; }
    let zones = parse_zones(&lines, &mut feed); // primeiro: os compromissos dependem deles
    parse_events(&lines, &zones, &mut feed);
    feed.ok = true;
    feed
}
fn parse_zones(lines: &[Cow<[u8]>], feed: &mut Feed) -> HashMap<Vec<u8>, usize> {
    let (mut budget, none, mut by_id) = (2_000_000i64, HashMap::new(), HashMap::new());
    let (mut z, mut inside, mut sub) = (Zone::default(), false, false);
    let (mut at, mut from, mut to, mut rule, mut more) = (None, 0, 0, None, vec![]);
    for l in lines.iter().filter_map(|s| parse_line(s)) {
        let zone = l.value.eq_ignore_ascii_case(b"VTIMEZONE");
        match l.name.as_slice() {
            b"BEGIN" if zone => { z = Zone::default(); inside = true; }
            _ if !inside => {}
            b"END" if zone => {
                z.close();
                if !z.id.is_empty() { by_id.insert(z.id.clone(), feed.zones.len()); feed.zones.push(std::mem::take(&mut z)); }
                inside = false;
            }
            b"BEGIN" => { sub = true; at = None; (from, to) = (0, 0); rule = None; more.clear(); }
            b"END" => {
                sub = false;
                let Some(When { t: first, .. }) = at else { continue };
                let mut add = |t| z.shifts.push(Shift { at: t, from, to });
                match &rule {
                    Some(r) => each(r, first, civil(2100, 1, 1), &mut budget, |t| {
                        if past(r, t, |w| w - from as i64) { return false; }
                        add(t);
                        true
                    }),
                    None => add(first),
                }
                for w in &more { let w: &When = w; add(w.t); }
            }
            b"TZID" if !sub => z.id = l.value.to_vec(),
            _ if !sub => {}
            b"DTSTART" => at = parse_when(l.value, None, &none),
            b"TZOFFSETFROM" => from = parse_offset(l.value),
            b"TZOFFSETTO" => to = parse_offset(l.value),
            b"RRULE" => rule = parse_rule(l.value),
            b"RDATE" => parse_whens(&l, &none, &mut more),
            _ => {}
        }
    }
    by_id
}
/// Depois do UNTIL? `utc` converte a hora de parede da série.
fn past(r: &Rule, t: i64, utc: impl Fn(i64) -> i64) -> bool {
    r.until.is_some_and(|u| match u.kind { Kind::Date => day_of(t) > day_of(u.t), Kind::Utc => utc(t) > u.t, _ => t > u.t })
}
fn parse_events(lines: &[Cow<[u8]>], zones: &HashMap<Vec<u8>, usize>, feed: &mut Feed) {
    let (mut ev, mut end, mut dur, mut inside, mut depth) = (Event::default(), None, None, false, 0u32);
    let mut seen: HashMap<(Vec<u8>, Option<i64>), usize> = HashMap::new(); // a mesma versão pode vir repetida: vale a de SEQUENCE maior
    for l in lines.iter().filter_map(|s| parse_line(s)) {
        if l.name == b"BEGIN" {
            if inside { depth += 1; } else if l.value.eq_ignore_ascii_case(b"VEVENT") { (ev, end, dur, inside, depth) = (Event::default(), None, None, true, 0); }
            continue;
        }
        if !inside { continue; }
        if l.name == b"END" {
            if depth > 0 { depth -= 1; continue; } // fim de um VALARM
            inside = false;
            let Some(start) = ev.start else { continue };
            let date = start.kind == Kind::Date;
            ev.dur = match (dur, &end) { (Some(d), _) => d, (_, Some(e)) => feed.utc(e) - feed.utc(&start), _ if date => DAY, _ => 0 };
            if date { ev.dur = day_of(ev.dur).max(1) * DAY; }
            ev.dur = ev.dur.max(0);
            if !ev.uid.is_empty() {
                let key = (ev.uid.clone(), ev.recur.map(|w| feed.utc(&w)));
                if let Some(&i) = seen.get(&key) { if ev.seq >= feed.events[i].seq { feed.events[i] = std::mem::take(&mut ev); } continue; }
                seen.insert(key, feed.events.len());
            }
            feed.events.push(std::mem::take(&mut ev));
            continue;
        }
        if depth > 0 { continue; }
        let when = || parse_when(l.value, l.tzid.as_deref(), zones);
        match l.name.as_slice() {
            b"UID" => ev.uid = l.value.to_vec(),
            b"SUMMARY" => ev.title = plain(l.value),
            b"DTSTART" => ev.start = when(),
            b"DTEND" => end = when(),
            b"DURATION" => dur = Some(parse_duration(l.value)),
            b"RRULE" => ev.rule = parse_rule(l.value),
            b"RDATE" => parse_whens(&l, zones, &mut ev.extra),
            b"EXDATE" => parse_whens(&l, zones, &mut ev.except),
            b"RECURRENCE-ID" => ev.recur = when(),
            b"STATUS" => ev.cancelled = l.value.eq_ignore_ascii_case(b"CANCELLED"),
            b"SEQUENCE" => ev.seq = atoi(l.value),
            _ => {}
        }
    }
}

// ---------- compromissos na hora deste PC ----------
/// Um pedaço por dia: quem atravessa a meia-noite aparece também nos dias seguintes (`cont`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Piece { pub start: i64, pub mins: i32, pub all_day: bool, pub cont: bool, pub title: String }

/// `from`/`to`: hora de parede deste PC, [from, to). `to_local` converte um instante utc para a hora de parede deste PC.
pub fn expand(feed: &Feed, from: i64, to: i64, to_local: impl Fn(i64) -> i64) -> Vec<Piece> {
    let mut out: Vec<Piece> = vec![];
    if !feed.ok || to <= from { return out; }
    let (mut swapped, mut dead): (HashMap<&[u8], Vec<When>>, HashSet<&[u8]>) = Default::default();
    for e in feed.events.iter().filter(|e| !e.uid.is_empty()) {
        if let Some(w) = e.recur { swapped.entry(&e.uid).or_default().push(w); } else if e.cancelled { dead.insert(&e.uid); }
    }
    let mut budget = 20_000_000i64;
    for e in &feed.events {
        let Some(start) = e.start else { continue };
        if e.cancelled || dead.contains(e.uid.as_slice()) { continue; }
        let date = start.kind == Kind::Date;
        let (mut no_time, mut no_day) = (HashSet::new(), HashSet::new()); // EXDATE e dias trocados por RECURRENCE-ID
        if e.recur.is_none() {
            for w in e.except.iter().chain(swapped.get(e.uid.as_slice()).into_iter().flatten()) {
                if date || w.kind == Kind::Date { no_day.insert(day_of(w.t)); } else { no_time.insert(feed.utc(w)); }
            }
        }
        let mut emit = |w: &When| -> bool { // false: não cabe mais nada
            if out.len() >= MAX_OUT { return false; }
            let u = feed.utc(w);
            if no_day.contains(&day_of(w.t)) || (!date && no_time.contains(&u)) { return true; }
            let wall = date || w.kind == Kind::Floating;
            let s = if wall { w.t } else { to_local(u) };
            let f = if e.dur == 0 { s } else if wall { s + e.dur } else { to_local(u + e.dur) };
            if s >= to || (f <= from && s < from) { return true; }
            for d in day_of(s).max(day_of(from)).. {
                let (a, b) = (s.max(d * DAY), f.min((d + 1) * DAY));
                if out.len() >= MAX_OUT || a >= to || (d > day_of(s) && a >= f) { break; }
                let all_day = date || b - a >= DAY;
                out.push(Piece { start: a, mins: if all_day { 1440 } else { ((b - a) / 60).max(0) as i32 }, all_day, cont: d > day_of(s), title: e.title.clone() });
            }
            true
        };
        match &e.rule {
            Some(r) if e.recur.is_none() => each(r, start.t, day_of(to) + 1, &mut budget, |t| {
                let w = When { t, ..start };
                if t != start.t && (if date { r.until.is_some_and(|u| day_of(t) > day_of(u.t)) } else { past(r, t, |_| feed.utc(&w)) }) { return false; }
                emit(&w)
            }),
            _ => { emit(&start); }
        }
        for w in e.extra.iter().filter(|w| date == (w.kind == Kind::Date) && w.t != start.t) { emit(w); } // repetida na série não aparece duas vezes
    }
    out.sort_by_key(|p| (p.start, !p.all_day));
    out
}

#[cfg(test)]
mod tests { // tests/ical_tests.cpp, na mesma ordem, e entradas hostis no fim
    use super::*;
    fn at(y: i32, m: i32, d: i32) -> i64 { civil(y, m, d) * DAY }
    fn brt(u: i64) -> i64 { u - 3 * 3600 } // PC em São Paulo
    const TZ: &str = "BEGIN:VTIMEZONE\r\nTZID:America/Sao_Paulo\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:-0300\r\nTZOFFSETTO:-0300\r\nDTSTART:19700101T000000\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
        BEGIN:VTIMEZONE\r\nTZID:America/New_York\r\n\
        BEGIN:DAYLIGHT\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nDTSTART:19700308T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nEND:DAYLIGHT\r\n\
        BEGIN:STANDARD\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nDTSTART:19701101T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
    fn cal(body: &str) -> String { format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{TZ}{body}END:VCALENDAR\r\n") }
    fn ev(props: &str) -> String { evu(props, "a") }
    fn evu(props: &str, uid: &str) -> String { format!("BEGIN:VEVENT\r\nUID:{uid}\r\n{props}END:VEVENT\r\n") }
    fn run(body: &str, from: i64, to: i64) -> Vec<Piece> { expand(&parse(cal(body).as_bytes()), from, to, brt) }
    fn year(body: &str) -> Vec<Piece> { run(body, at(2026, 1, 1), at(2027, 1, 1)) }
    fn days(v: &[Piece]) -> String {
        v.iter().map(|p| { let ((_, m, d), t) = (from_civil(day_of(p.start)), p.start.rem_euclid(DAY)); if p.all_day { format!("{d}/{m}") } else { format!("{d}/{m}@{}:{:02}", t / 3600, t / 60 % 60) } }).collect::<Vec<_>>().join(" ")
    }
    #[track_caller]
    fn same(v: &[Piece], want: &str, what: &str) { assert_eq!(days(v), want, "{what}"); }

    #[test]
    fn link() {
        let path = |l: &str| link_path(l).unwrap();
        let good = "https://calendar.google.com/calendar/ical/eu%40gmail.com/private-0123abc/basic.ics";
        assert_eq!(path(good).as_deref(), Some("/calendar/ical/eu%40gmail.com/private-0123abc/basic.ics"));
        assert!(path(&format!("  {good}\r\n")).is_some());
        for bad in ["http://calendar.google.com/calendar/ical/a/private-1/basic.ics", "webcal://calendar.google.com/calendar/ical/a/private-1/basic.ics",
            "https://calendar.google.com.exemplo.com/calendar/ical/a/basic.ics", "https://calendar.google.com@exemplo.com/calendar/ical/a/basic.ics", "https://calendar.google.com:8080/calendar/ical/a/basic.ics",
            "https://calendar.google.com/calendar/u/0/r", "", "https://calendar.google.com/calendar/ical/a b/basic.ics", "https://calendar.google.com/calendar/ical/ação/basic.ics", "ççççççççççççççççççççççççççççççç"] {
            assert_eq!(path(bad), None, "{bad}");
        }
    }
    #[test]
    fn datas() {
        assert_eq!((civil(1970, 1, 1), civil(2000, 3, 1), dow(civil(2026, 12, 25))), (0, 11017, 5));
        for z in -140000..150000 { let (y, m, d) = from_civil(z); assert!(civil(y, m, d) == z && d >= 1 && d <= days_in(y, m)); }
    }
    #[test]
    fn arquivo() {
        assert!(!parse(b"").ok && !parse("<html>entre na sua conta</html>".as_bytes()).ok);
        let s = cal(&ev("DTSTART:20260302T120000Z\r\n"));
        assert!(parse(s.as_bytes()).ok && !parse(&s.as_bytes()[..s.len() - 20]).ok);
        let head = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20260302T120000Z\r\nSUMMARY:Reuni\xC3\r\n \xA3o\\, sala 2\\; pauta\\nlonga\r\nBEGIN:VALARM\r\nSUMMARY:errado\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let f = parse(head);
        assert_eq!((f.events.len(), f.events[0].title.as_str()), (1, "Reunião, sala 2; pauta longa"));
        assert!(year(&(ev("DTSTART:20261340T120000Z\r\n") + &evu("SUMMARY:sem data\r\n", "b"))).is_empty());
    }
    #[test]
    fn fuso() {
        same(&year(&ev("DTSTART:20260302T120000Z\r\nDTEND:20260302T130000Z\r\n")), "2/3@9:00", "UTC vira a hora daqui");
        same(&year(&ev("DTSTART;TZID=America/Sao_Paulo:20260302T140000\r\nDTEND;TZID=America/Sao_Paulo:20260302T150000\r\n")), "2/3@14:00", "mesmo fuso");
        same(&year(&ev("DTSTART;TZID=\"America/New_York\":20260302T100000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n")), "2/3@12:00 9/3@11:00 16/3@11:00", "horário de verão de lá muda a hora daqui");
        same(&year(&ev("DTSTART;TZID=America/New_York:20261026T100000\r\nRRULE:FREQ=WEEKLY;COUNT=2\r\n")), "26/10@11:00 2/11@12:00", "fim do horário de verão");
        same(&year(&(ev("DTSTART;TZID=America/New_York:20260308T023000\r\n") + &evu("DTSTART;TZID=America/New_York:20261101T013000\r\n", "b"))), "8/3@4:30 1/11@2:30", "hora que não existe e hora repetida");
        same(&year(&(ev("DTSTART:20260302T140000\r\n") + &evu("DTSTART;TZID=Lugar/Nenhum:20260303T140000\r\n", "b"))), "2/3@14:00 3/3@14:00", "sem fuso conhecido vale a hora daqui");
        same(&year(&ev("DTSTART:20260303T010000Z\r\nDTEND:20260303T020000Z\r\n")), "2/3@22:00", "o fuso pode mudar o dia");
    }
    #[test]
    fn dia_inteiro() {
        let v = year(&ev("DTSTART;VALUE=DATE:20260302\r\nDTEND;VALUE=DATE:20260303\r\n"));
        same(&v, "2/3", "dia inteiro não anda com o fuso");
        assert!(v[0].all_day);
        same(&year(&ev("DTSTART;VALUE=DATE:20260302\r\nDTEND;VALUE=DATE:20260305\r\n")), "2/3 3/3 4/3", "o último dia (DTEND) não conta");
        same(&year(&ev("DTSTART;VALUE=DATE:20260302\r\n")), "2/3", "sem fim: um dia");
        same(&run(&ev("DTSTART;VALUE=DATE:20260228\r\nDTEND;VALUE=DATE:20260310\r\n"), at(2026, 3, 3), at(2026, 3, 5)), "3/3 4/3", "só os dias da janela");
        let v = year(&ev("DTSTART;TZID=America/Sao_Paulo:20260302T220000\r\nDTEND;TZID=America/Sao_Paulo:20260304T020000\r\n"));
        assert_eq!(v.iter().map(|p| (p.mins, p.cont, p.all_day)).collect::<Vec<_>>(), [(120, false, false), (1440, true, true), (120, true, false)]);
        assert_eq!(year(&ev("DTSTART:20260302T120000Z\r\nDURATION:PT1H30M\r\n"))[0].mins, 90);
    }
    fn rule(start: &str, r: &str, more: &str) -> Vec<Piece> { year(&ev(&format!("DTSTART;VALUE=DATE:{start}\r\nRRULE:{r}\r\n{more}"))) }
    #[test]
    fn repeticao() {
        for (start, r, want, what) in [
            ("20260301", "FREQ=DAILY;INTERVAL=2;COUNT=3", "1/3 3/3 5/3", "dia sim, dia não"),
            ("20260302", "FREQ=DAILY;UNTIL=20260304", "2/3 3/3 4/3", "UNTIL inclui o último dia"),
            ("20260302", "FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=5", "2/3 4/3 6/3 9/3 11/3", "dias da semana"),
            ("20260303", "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO", "3/3 8/3 17/3 22/3", "semana começa na segunda"),
            ("20260303", "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU", "3/3 15/3 17/3 29/3", "semana começa no domingo"),
            ("20260131", "FREQ=MONTHLY;COUNT=4", "31/1 31/3 31/5 31/7", "dia 31 pula meses curtos"),
            ("20260113", "FREQ=MONTHLY;BYDAY=2TU;COUNT=3", "13/1 10/2 10/3", "segunda terça do mês"),
            ("20260130", "FREQ=MONTHLY;BYDAY=-1FR;COUNT=3", "30/1 27/2 27/3", "última sexta do mês"),
            ("20260131", "FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=3", "31/1 28/2 31/3", "último dia do mês"),
            ("20260130", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=3", "30/1 27/2 31/3", "último dia útil"),
            ("20240229", "FREQ=YEARLY", "", "29/2 só em ano bissexto"),
            ("20101225", "FREQ=YEARLY", "25/12", "aniversário antigo aparece este ano"),
            ("20260510", "FREQ=YEARLY;BYMONTH=5;BYDAY=2SU", "10/5", "segundo domingo de maio"),
            ("20260302", "FREQ=YEARLY;BYWEEKNO=20", "2/3", "regra não suportada: só a primeira vez"),
        ] { same(&rule(start, r, ""), want, what); }
        same(&year(&ev("DTSTART;TZID=America/Sao_Paulo:20260302T220000\r\nRRULE:FREQ=DAILY;UNTIL=20260305T005959Z\r\n")), "2/3@22:00 3/3@22:00", "UNTIL em UTC respeita o fuso");
        assert_eq!(rule("20200101", "FREQ=DAILY", "").len(), 365);
        assert!(year(&ev("DTSTART;VALUE=DATE:16010101\r\nRRULE:FREQ=MONTHLY;BYMONTH=2;BYMONTHDAY=31\r\n")).is_empty());
    }
    #[test]
    fn excecoes() {
        same(&rule("20260302", "FREQ=DAILY;COUNT=4", "EXDATE;VALUE=DATE:20260303,20260305\r\n"), "2/3 4/3", "EXDATE tira o dia e COUNT conta com ele");
        let serie = "DTSTART;TZID=America/New_York:20260302T100000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nSUMMARY:serie\r\n";
        let more = |x: &str| year(&ev(&format!("{serie}{x}")));
        same(&more("EXDATE;TZID=America/New_York:20260309T100000\r\n"), "2/3@12:00 16/3@11:00", "EXDATE com fuso");
        same(&more("EXDATE:20260309T140000Z\r\n"), "2/3@12:00 16/3@11:00", "EXDATE em UTC");
        same(&more("RDATE;TZID=America/New_York:20260304T100000\r\n"), "2/3@12:00 4/3@12:00 9/3@11:00 16/3@11:00", "RDATE soma um dia");
        let v = year(&(ev(serie) + &ev("RECURRENCE-ID;TZID=America/New_York:20260309T100000\r\nDTSTART;TZID=America/New_York:20260310T150000\r\nSUMMARY:mudou\r\n")));
        same(&v, "2/3@12:00 10/3@16:00 16/3@11:00", "um dia da série mudou de hora");
        assert_eq!(v[1].title, "mudou");
        same(&year(&(ev(serie) + &ev("RECURRENCE-ID:20260309T140000Z\r\nDTSTART:20260309T140000Z\r\nSTATUS:CANCELLED\r\n"))), "2/3@12:00 16/3@11:00", "um dia da série cancelado");
        assert!(year(&(ev(&format!("{serie}STATUS:CANCELLED\r\n")) + &ev("RECURRENCE-ID:20260309T140000Z\r\nDTSTART:20260309T140000Z\r\n"))).is_empty());
        same(&year(&(ev("SEQUENCE:2\r\nDTSTART:20260303T120000Z\r\n") + &ev("SEQUENCE:1\r\nDTSTART:20260302T120000Z\r\n"))), "3/3@9:00", "vale a versão mais nova");
    }
    #[test]
    fn hostil() {
        // contas no limite: nada estoura nem entra em laço
        for p in ["DTSTART:99981231T235960Z\r\nDURATION:P99999999999999999999W9999999999W\r\nRRULE:FREQ=YEARLY;INTERVAL=10000\r\n", "DTSTART;VALUE=DATE:16010101\r\nDTEND;VALUE=DATE:99981231\r\nRRULE:FREQ=DAILY;INTERVAL=1\r\n",
            "DTSTART:20260302T120000Z\r\nDTEND:16010101T000000Z\r\nSEQUENCE:-99999999999999999999\r\n", "DTSTART:20260302T120000Z\r\nRRULE:FREQ=MONTHLY;COUNT=99999999999;INTERVAL=-1;BYDAY=\r\n",
            "DTSTART:20260302T1\r\nRRULE:;;;=;FREQ\r\nEXDATE:,,,/\r\n", "DTSTART;TZID=:\r\n;:\r\nX\r\n"] {
            assert!(year(&ev(p)).len() <= MAX_OUT, "{p}");
        }
        // mil séries diárias enormes: para no limite de saída
        let many: String = (0..200).map(|i| evu("DTSTART;VALUE=DATE:20260101\r\nDTEND;VALUE=DATE:20270101\r\nRRULE:FREQ=DAILY\r\n", &i.to_string())).collect();
        assert_eq!(year(&many).len(), MAX_OUT);
        // listas gigantes e fuso com milhares de mudanças
        let t = std::time::Instant::now();
        let big = "MO,1TU,-1WE,".repeat(100_000);
        assert!(year(&ev(&format!("DTSTART:20260101T000000Z\r\nRRULE:FREQ=MONTHLY;BYDAY={big}SU\r\n"))).len() > 12);
        let shifts = "RDATE:20260101T000000\r\n".repeat(200_000);
        let zone = format!("BEGIN:VTIMEZONE\r\nTZID:Z\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:+9999\r\nTZOFFSETTO:-9999\r\nDTSTART:19700101T000000\r\n{shifts}END:STANDARD\r\nEND:VTIMEZONE\r\n");
        assert!(!year(&(zone + &ev("DTSTART;TZID=Z:20260101T000000\r\nRRULE:FREQ=DAILY\r\n"))).is_empty());
        assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
        assert!(!parse(&vec![b'A'; MAX_FEED + 1]).ok);
        // lixo derivado de um arquivo bom: qualquer corte ou byte trocado termina sem panic
        let good = cal(&ev("DTSTART;TZID=America/New_York:20260302T100000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,-1FR;UNTIL=20260501\r\nEXDATE:20260309T140000Z\r\nSUMMARY:ação\r\n")).into_bytes();
        for i in 0..good.len() { for b in [0u8, b';', b':', b'9', b'-', 0xFF, b'\n'] { let mut g = good.clone(); g[i] = b; expand(&parse(&g), at(2026, 1, 1), at(2027, 1, 1), brt); } }
    }
}
