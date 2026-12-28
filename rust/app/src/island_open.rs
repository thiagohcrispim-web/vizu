//! Fonte: IslandOpen.inc.h (a ilha aberta: abas e blocos do Início). Dono: B.
//! Cada aba é desenhada por `panel` e registra o que é clicável no Pen; island::act executa.
use crate::{agenda, ai_battery::{self, Provider, State}, ai_notch, clock::{self, Phase, POMO_TIMES}, island::{bars, inset, Colors, Pen}, island_files as files, music_ui::{self, Glyph}, widgets::{self, perf, Kind}};
use std::cell::RefCell;
use vizu_core::{disks::{self, Disk}, i18n::{current, month_name, t, Lang}, media::Player, reg::{read_bool, read_dword, read_str, write_dword, write_str}, tf, ui::*, win::{now_ms, Target}};

pub const TABS: usize = 5;
pub const HOME_TAB: usize = 0;
pub const MUSIC_TAB: usize = 1;
pub const AGENDA_TAB: usize = 2;
pub const FILES_TAB: usize = 3;
pub const AI_TAB: usize = 4;
// Ids do que é clicável; os que terminam em 0 são o primeiro de uma sequência.
pub const TAB0: i32 = 1;
pub const GEAR: i32 = 10;
pub const TO_AGENDA: i32 = 11;
pub const TO_MUSIC: i32 = 12;
pub const PREV: i32 = 13;
pub const PLAY: i32 = 14;
pub const NEXT: i32 = 15;
pub const SEEK: i32 = 16;
pub const EVENT: i32 = 17;
pub const SIGN: i32 = 18;
pub const FOCUS: i32 = 19;
pub const TO_AI: i32 = 20;
pub const DAY0: i32 = 30;
pub const FILE0: i32 = 50;
pub const CUT0: i32 = 60;
pub const CONV: i32 = 70;
pub const CLEAR: i32 = 71;
pub const FMT0: i32 = 72;

const HOME: &str = "M3 10.5L12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-7H9v7H4a1 1 0 0 1-1-1z";
const MUSIC: &str = "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0a3 3 0 1 1 6 0M21 16a3 3 0 1 1-6 0a3 3 0 1 1 6 0";
const AGENDA: &str = "M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM16 2v4M8 2v4M3 10h18";
const FILES: &str = "M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z";
const AI: &str = "M21 12a9 9 0 1 1-4.5-7.8M12 8l1.2 2.8L16 12l-2.8 1.2L12 16l-1.2-2.8L8 12l2.8-1.2z";
/// Ícones Feather das abas: Início, Música, Agenda, Arquivos, IA.
pub const TAB_ICONS: [&str; 5] = [HOME, MUSIC, AGENDA, FILES, AI];
pub fn tab_name(i: usize) -> &'static str { [t("Início", "Home", "Inicio"), t("Música", "Music", "Música"), "Agenda", t("Arquivos", "Files", "Archivos"), t("IA", "AI", "IA")][i] }
fn tabs() -> u32 { match read_dword("IslandTabs", 31) & 31 { 0 => 31, v => v } }
pub fn tab_on(i: usize) -> bool { tabs() >> i & 1 != 0 }
pub fn first_tab() -> usize { (0..TABS).find(|i| tab_on(*i)).unwrap_or(0) }
/// Pelo menos uma fica ligada.
pub fn toggle_tab(i: usize) { let v = tabs() ^ 1 << i; if v != 0 { write_dword("IslandTabs", v); } }

// Blocos do Início: até 3, na ordem em que foram escolhidos (IslandBlocks, nomes separados por ponto e vírgula).
const KEYS: [&str; 6] = ["hora", "agenda", "musica", "foco", "pc", "ia"];
const B_TIME: usize = 0;
const B_AGENDA: usize = 1;
const B_MUSIC: usize = 2;
pub const B_FOCUS: usize = 3;
const B_PC: usize = 4;
const B_AI: usize = 5;
const MAX_BLOCKS: usize = 3;
pub const BLOCK_ICONS: [&str; 6] = ["M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M12 6v6l4 2", AGENDA, MUSIC,
    "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M16 12a4 4 0 1 1-8 0a4 4 0 1 1 8 0", "M22 12h-4l-3 9L9 3l-3 9H2", AI];
pub fn block_name(i: usize) -> &'static str {
    [t("Hora", "Time", "Hora"), "Agenda", t("Música", "Music", "Música"), t("Foco", "Focus", "Foco"), t("Estado do PC", "PC status", "Estado del PC"), t("Uso de IA", "AI usage", "Uso de IA")][i]
}
pub fn blocks() -> Vec<usize> {
    let mut r = vec![];
    for k in read_str("IslandBlocks", "hora;agenda;musica").split(';') {
        if let Some(i) = KEYS.iter().position(|x| *x == k).filter(|i| !r.contains(i) && r.len() < MAX_BLOCKS) { r.push(i); }
    }
    if r.is_empty() { vec![0, 1, 2] } else { r }
}
/// Tira, ou põe no fim; com 3 escolhidos é preciso tirar um antes.
pub fn toggle_block(i: usize) {
    let mut v = blocks();
    if let Some(at) = v.iter().position(|x| *x == i) { if v.len() > 1 { v.remove(at); } } else if v.len() < MAX_BLOCKS { v.push(i); }
    write_str("IslandBlocks", &v.iter().map(|b| KEYS[*b]).collect::<Vec<_>>().join(";"));
}
/// Abre ao passar o cursor (senão, ao clicar).
pub fn hover() -> bool { read_bool("IslandOpen", true) }

// ---------- dados ----------
/// O que a ilha aberta mostra. Lido ao abrir e a cada segundo; o desenho só consulta.
struct Data { items: Vec<agenda::Item>, disk: Option<Disk>, ai: [Provider; 2], bat: String, /** Última leitura da agenda, do disco e da bateria. */ at: [f64; 3] }
thread_local! { static DATA: RefCell<Data> = const { RefCell::new(Data { items: vec![], disk: None, ai: [NO_AI; 2], bat: String::new(), at: [-1e9; 3] }) }; }
const NO_AI: Provider = Provider { h5: ai_battery::Usage { pct: None, reset: 0 }, week: ai_battery::Usage { pct: None, reset: 0 }, state: State::Reading, fetched: 0, backoff: 0 };
/// `notify`: a ilha, que recebe FRESH quando a bateria e o uso de IA chegarem. `opening`: relê tudo.
pub fn read(notify: Target, tab: usize, opening: bool) {
    let now = now_ms();
    let due = |i: usize, every: f64| DATA.with_borrow_mut(|d| { let go = (opening && i < 2) || now - d.at[i] > every; if go { d.at[i] = now; } go });
    if due(0, 10_000.0) {
        let mut v = agenda::all(agenda::today() - 7, 15);
        v.sort_by_key(|a| a.at);
        DATA.with_borrow_mut(|d| d.items = v);
    }
    if due(1, 30_000.0) { let k = disks::system(); DATA.with_borrow_mut(|d| d.disk = k); }
    if widgets::window(Kind::Perf).is_none() { perf::sample(false, false); }
    if widgets::window(Kind::Bat).is_none() && due(2, 60_000.0) { ai_battery::refresh_batteries(notify); }
    let bat = ai_battery::devices().first().map(|d| if d.pct >= 0 { format!("{} {}%", d.name, d.pct) } else { d.name.clone() }).unwrap_or_default();
    if tab == AI_TAB || (tab == HOME_TAB && blocks().contains(&B_AI)) { ai_battery::refresh_usage(ai_notch::window().map_or(notify, Target::new), false); } // no máximo uma consulta a cada 5 min
    let ai = ai_battery::usage();
    DATA.with_borrow_mut(|d| (d.bat, d.ai) = (bat, ai));
}
fn day_items(d: &Data, day: i64) -> Vec<&agenda::Item> { d.items.iter().filter(|a| a.day() == day).collect() }
/// "QUA" vira "Qua".
pub fn day_short(dow: usize) -> String { let mut c = agenda::week_short(dow).chars(); c.next().into_iter().chain(c.as_str().to_lowercase().chars()).collect() }
fn capital(s: &str) -> String { let mut c = s.chars(); c.next().into_iter().flat_map(char::to_uppercase).chain(c.as_str().chars()).collect() }
fn dur_text(m: i32) -> String { if m < 60 { format!("{m} min") } else if m % 60 != 0 { format!("{} h {:02}", m / 60, m % 60) } else { format!("{} h", m / 60) } }
fn used(a: &Provider) -> Option<f64> { a.h5.pct.filter(|_| a.fetched > 0) }
fn ai_empty(d: &Data) -> bool { d.ai.iter().all(|a| a.h5.pct.is_none()) }

/// Largura da ilha aberta em cada aba, em px a 100 %.
pub fn panel_w(tab: usize) -> f32 { if tab == HOME_TAB { [440.0, 560.0, 760.0][blocks().len() - 1] } else { [0.0, 520.0, 580.0, 640.0, 600.0][tab] } }
/// Altura do conteúdo, em px a 100 %. `day`: o da aba Agenda (0 = segunda).
pub fn panel_h(tab: usize, day: i64, music: bool) -> f32 {
    match tab {
        HOME_TAB => 112.0,
        MUSIC_TAB => if music { 124.0 } else { 132.0 },
        AGENDA_TAB => 100.0 + 40.0 * DATA.with_borrow(|d| day_items(d, agenda::monday(agenda::today()) + day).len()).clamp(1, 4) as f32,
        AI_TAB => if DATA.with_borrow(ai_empty) { 160.0 } else { 108.0 },
        _ => files::panel_h(),
    }
}

// ---------- desenho ----------
fn level(c: &Colors, v: f64) -> Color { if v >= ai_notch::crit() as f64 { rgb(if c.light { 0xD93A2E } else { 0xFF5A52 }) } else if v >= ai_notch::warn() as f64 { rgb(if c.light { 0xB97A00 } else { 0xF2B824 }) } else { c.acc } }
/// Desenha a aba em (x, y) com largura `w`, em pixels.
pub fn panel(d: &mut Pen, tab: usize, day: i64, x: f32, y: f32, w: f32, pl: Option<&Player>) {
    if tab == FILES_TAB { return files::panel(d, x, y, w); }
    DATA.with_borrow(|v| match tab { HOME_TAB => home(d, v, x, y, w, pl), MUSIC_TAB => music(d, x, y, w, pl), AGENDA_TAB => week(d, v, day, x, y, w), _ => ai(d, v, x, y, w) });
}
fn hole(c: &Colors) -> Color { rgba(if c.light { 0 } else { 0xFFFFFF }, 0.12) }
fn title_of(p: &Player) -> &str { if p.title.is_empty() { music_ui::untitled() } else { &p.title } }

/// Até 3 blocos de 112 px, na ordem escolhida.
fn home(d: &mut Pen, v: &Data, x: f32, y: f32, w: f32, pl: Option<&Player>) {
    let (s, c, now, today) = (d.s, d.c, agenda::now(), agenda::today());
    let list = blocks();
    let g = 10.0 * s;
    let bw = (w - (list.len() - 1) as f32 * g) / list.len() as f32;
    for (n, b) in list.into_iter().enumerate() {
        let bx = x + n as f32 * (bw + g);
        let (tx, tw, r) = (bx + 16.0 * s, bw - 32.0 * s, rect(bx, y, bx + bw, y + 112.0 * s));
        let small = |d: &Pen, t: &str, dy: f32| d.text(t, tx, y + dy * s, tw, 16.0, 12.0, c.text2, NORMAL, LEFT);
        let head = |d: &Pen, a: &str, name: &str, sub: &str, left: f32| { // rótulo em cima, nome e detalhe embaixo
            small(d, a, 14.0);
            let w = bx + bw - 14.0 * s - left;
            d.text(name, left, y + 60.0 * s, w, 20.0, 14.0, c.text, MEDIUM, LEFT);
            d.text(sub, left, y + 80.0 * s, w, 16.0, 12.0, c.text2, NORMAL, LEFT);
        };
        match b {
            B_TIME => {
                d.card(r, 16.0 * s, 0.0);
                d.text(&agenda::hm(now), tx - s, y + 18.0 * s, tw, 52.0, 46.0, c.text, MEDIUM, LEFT);
                let (_, m, dd) = vizu_core::ical::from_civil(today);
                let name = agenda::week_name(agenda::dow(today)).split('-').next().unwrap_or_default(); // "Quarta-feira" vira "Quarta"
                let mon = month_name(m as u32);
                small(d, &if current() == Lang::En { format!("{name}, {mon} {dd}") } else { format!("{name}, {dd} de {mon}") }, 80.0);
            }
            B_AGENDA => { // o próximo de hoje
                let hot = d.hit(TO_AGENDA, r);
                d.card(r, 16.0 * s, hot);
                let ev = day_items(v, today).into_iter().find(|a| !a.all_day && !a.cont && a.at >= now);
                let top = match ev.map(|e| e.at - now) {
                    None => "Agenda".into(), Some(0) => t("Agora", "Now", "Ahora").into(), Some(m) if m <= 60 => tf!(("Em {} min", "In {} min", "En {} min"), m), Some(_) => t("Hoje", "Today", "Hoy").to_string(),
                };
                match ev {
                    Some(e) => head(d, &top, &e.title, &format!("{} · {}", agenda::hm(e.at), dur_text(e.dur)), tx),
                    None => head(d, &top, t("Nenhum evento hoje", "No events today", "Ningún evento hoy"), t("Dia livre", "Free day", "Día libre"), tx),
                }
            }
            B_MUSIC => {
                let hot = d.hit(TO_MUSIC, r);
                d.card(r, 16.0 * s, hot);
                if let Some(p) = pl {
                    music_ui::cover(d.p, p, d.sq(tx, y + 58.0 * s, 40.0, 40.0), 9.0 * s, d.k(hole(c), 1.0), d.k(c.text, 1.0), d.a);
                    let who = if p.artist.is_empty() { music_ui::app_name(&p.app) } else { p.artist.clone() };
                    head(d, if p.playing { t("Tocando", "Playing", "Sonando") } else { t("Pausada", "Paused", "En pausa") }, title_of(p), &who, tx + 52.0 * s);
                } else {
                    d.icon(MUSIC, tx, y + 65.0 * s, 26.0, c.text2, 1.4);
                    head(d, t("Música", "Music", "Música"), t("Nada tocando", "Nothing playing", "Nada sonando"), t("Abra um player", "Open a player", "Abre un reproductor"), tx + 38.0 * s);
                }
            }
            B_FOCUS => { // o mesmo Pomodoro do relógio
                let hot = d.hit(FOCUS, r);
                d.card(r, 16.0 * s, hot);
                let run = clock::pomodoro();
                let left = run.map_or(POMO_TIMES[clock::opts().pomo_times.min(2) as usize][0] as u64 * 60, |p| p.left_ms.div_ceil(1000));
                d.text(&format!("{}:{:02}", left / 60, left % 60), tx - s, y + 34.0 * s, tw, 42.0, 34.0, if run.is_some_and(|p| !p.paused) { c.text } else { c.text2 }, MEDIUM, LEFT);
                small(d, if run.is_some_and(|p| p.phase != Phase::Focus) { t("Pausa", "Break", "Pausa") } else { t("Foco", "Focus", "Foco") }, 14.0);
                small(d, match run { None => t("Clique para começar", "Click to start", "Haz clic para empezar"), Some(p) if p.paused => t("Clique para continuar", "Click to resume", "Haz clic para continuar"), _ => t("Clique para pausar", "Click to pause", "Haz clic para pausar") }, 80.0);
            }
            B_PC => { // disco, desempenho e bateria: os mesmos dados dos widgets
                d.card(r, 16.0 * s, 0.0);
                let rows = [
                    ("M22 12H2M5.45 5.11L2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11zM6 16h.01M10 16h.01",
                        v.disk.as_ref().map_or("—".into(), |k| format!("{}{}", disks::size_text(k.free), t(" livres", " free", " libres")))),
                    (BLOCK_ICONS[B_PC], if perf::get().slow { t("PC lento", "PC is slow", "PC lento") } else { t("PC leve", "PC running fine", "PC ligero") }.into()),
                    ("M3 7h14a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2zM23 11v2M5 11v2M9 11v2", if v.bat.is_empty() { t("Sem acessórios", "No accessories", "Sin accesorios").into() } else { v.bat.clone() }),
                ];
                for (i, (ic, text)) in rows.iter().enumerate() {
                    let dy = i as f32 * 30.0;
                    d.icon(ic, tx, y + (18.0 + dy) * s, 16.0, c.text2, 1.8);
                    d.text(text, tx + 26.0 * s, y + (14.0 + dy) * s, tw - 26.0 * s, 24.0, 13.0, c.text, NORMAL, LEFT);
                }
            }
            _ => { // limite de 5 horas de cada IA
                let hot = d.hit(TO_AI, r);
                d.card(r, 16.0 * s, hot);
                small(d, if ai_notch::shows_left() { t("IA · restante em 5 h", "AI · left in 5 h", "IA · restante en 5 h") } else { t("IA · usado em 5 h", "AI · used in 5 h", "IA · usado en 5 h") }, 14.0);
                for (i, a) in v.ai.iter().enumerate() {
                    let (u, dy) = (used(a), i as f32 * 32.0);
                    d.text(ai_battery::NAMES[i], tx, y + (36.0 + dy) * s, tw - 50.0 * s, 18.0, 13.0, c.text, MEDIUM, LEFT);
                    d.text(&u.map_or("—".into(), ai_notch::shown_pct), bx + bw - 66.0 * s, y + (36.0 + dy) * s, 50.0 * s, 18.0, 13.0, if u.is_some() { c.text } else { c.text2 }, MEDIUM, RIGHT);
                    d.bar(tx, y + (57.0 + dy) * s, tw, u.unwrap_or(0.0) / 100.0, level(c, u.unwrap_or(0.0)));
                }
            }
        }
    }
}

fn music(d: &mut Pen, x: f32, y: f32, w: f32, pl: Option<&Player>) {
    let (s, c, right) = (d.s, d.c, x + w);
    let Some(p) = pl else {
        return d.empty(x, y, w, 132.0, MUSIC, t("Nada tocando", "Nothing playing", "Nada sonando"), t("Abra o Spotify, o YouTube ou outro player.", "Open Spotify, YouTube or another player.", "Abre Spotify, YouTube u otro reproductor."), false);
    };
    music_ui::cover(d.p, p, d.sq(x, y + 6.0 * s, 112.0, 112.0), 20.0 * s, d.k(hole(c), 1.0), d.k(c.text, 1.0), d.a);
    let tx = x + 130.0 * s;
    let (tw, app) = (right - tx, music_ui::app_name(&p.app));
    d.text(title_of(p), tx, y, tw - 36.0 * s, 24.0, 18.0, c.text, MEDIUM, LEFT);
    d.text(&if p.artist.is_empty() { app } else { format!("{} · {app}", p.artist) }, tx, y + 24.0 * s, tw - 36.0 * s, 18.0, 13.0, c.text2, NORMAL, LEFT);
    bars(d.p, d.an, right - 16.0 * s, y + 21.0 * s, s, p.playing, d.k(c.acc, 1.0), d.k(c.text2, 1.0));
    let dur = p.duration > 0;
    d.bar(tx, y + 56.0 * s, tw, if dur { p.position as f64 / p.duration as f64 } else { 0.0 }, c.text);
    if dur && p.can.seek { d.hit(SEEK, rect(tx, y + 48.0 * s, right, y + 68.0 * s)); }
    d.text(&music_ui::time_text(p.position), tx, y + 63.0 * s, tw / 2.0, 18.0, 12.0, c.text2, NORMAL, LEFT);
    d.text(&if dur { music_ui::time_text(p.duration) } else { t("Ao vivo", "Live", "En vivo").into() }, tx + tw / 2.0, y + 63.0 * s, tw / 2.0, 18.0, 12.0, c.text2, NORMAL, RIGHT);
    for (i, (id, ok, g)) in [(PREV, p.can.prev, Glyph::Prev), (PLAY, true, if p.playing { Glyph::Pause } else { Glyph::Play }), (NEXT, p.can.next, Glyph::Next)].into_iter().enumerate() {
        let r = d.sq(tx + i as f32 * 46.0 * s, y + 84.0 * s, 40.0, 40.0);
        let hv = if ok { d.hit(id, r) } else { 0.0 };
        if id == PLAY { d.p.fill(r, 20.0 * s, d.k(c.text, 1.0 - 0.12 * hv)); } else if hv > 0.0 { d.p.fill(r, 20.0 * s, d.k(c.card2, hv)); }
        music_ui::glyph(d.p, g, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0, 15.0 * s, if id == PLAY { d.k(c.bg, 1.0) } else { d.k(c.text, if ok { 1.0 } else { 0.42 }) });
    }
}

fn week(d: &mut Pen, v: &Data, day: i64, x: f32, y: f32, w: f32) {
    let (s, c, right, monday) = (d.s, d.c, x + w, agenda::monday(agenda::today()));
    let g = 4.0 * s;
    let dw = (w - 6.0 * g) / 7.0;
    for i in 0..7 {
        let (l, on) = (x + i as f32 * (dw + g), monday + i);
        let r = rect(l, y, l + dw, y + 48.0 * s);
        let hv = d.hit(DAY0 + i as i32, r);
        if i == day { d.p.fill(r, 13.0 * s, d.k(c.card2, 1.0)); d.p.stroke(inset(r, 0.75 * s), 12.25 * s, d.k(c.acc, 1.0), 1.5 * s); }
        else if hv > 0.0 { d.p.fill(r, 13.0 * s, d.k(c.card, hv)); }
        d.text(&day_short(agenda::dow(on)), l, y + 6.0 * s, dw, 16.0, 12.0, c.text2, NORMAL, CENTER);
        d.text(&vizu_core::ical::from_civil(on).2.to_string(), l, y + 22.0 * s, dw, 19.0, 15.0, c.text, MEDIUM, CENTER);
        if !day_items(v, on).is_empty() { d.p.fill(d.sq((r.left + r.right) / 2.0 + 15.0 * s, y + 26.0 * s, 4.0, 4.0), 2.0 * s, d.k(c.text2, 1.0)); }
    }
    let ev = day_items(v, monday + day);
    let n = ev.len().clamp(1, 4);
    let mut yy = y + 58.0 * s;
    d.card(rect(x, yy, right, yy + n as f32 * 40.0 * s), 16.0 * s, 0.0);
    if ev.is_empty() { d.text(t("Nenhum evento neste dia.", "No events on this day.", "Ningún evento este día."), x, yy, w, 40.0, 14.0, c.text2, NORMAL, CENTER); }
    for (i, e) in ev.iter().take(n).enumerate() {
        if i > 0 { d.p.fill(rect(x, yy, right, yy + s), 0.0, d.k(c.line, 1.0)); }
        if i == 3 && ev.len() > 4 { // não cabe tudo: o resto fica na janela da Agenda
            d.text(&tf!(("Mais {} na Agenda", "{} more in the Agenda", "{} más en la Agenda"), ev.len() - 3), x + 14.0 * s, yy, w - 28.0 * s, 40.0, 13.0, c.text2, NORMAL, LEFT);
            break;
        }
        d.text(&if e.all_day { t("Dia", "Day", "Día").into() } else { agenda::hm(e.at) }, x + 14.0 * s, yy, 52.0 * s, 40.0, 14.0, c.text, MEDIUM, LEFT);
        d.text(&e.title, x + 76.0 * s, yy, w - 170.0 * s, 40.0, 14.0, c.text, NORMAL, LEFT);
        if e.dur != 0 && !e.all_day { d.text(&dur_text(e.dur), right - 84.0 * s, yy, 70.0 * s, 40.0, 12.0, c.text2, NORMAL, RIGHT); }
        yy += 40.0 * s;
    }
    yy = y + (68.0 + n as f32 * 40.0) * s;
    d.text(&capital(month_name(vizu_core::ical::from_civil(monday + day).1 as u32)), x, yy, w / 2.0, 32.0, 12.0, c.text2, NORMAL, LEFT);
    d.button(Some(EVENT), t("Novo evento", "New event", "Nuevo evento"), right, yy, Some("M12 5v14M5 12h14"), false);
}

fn ai(d: &mut Pen, v: &Data, x: f32, y: f32, w: f32) {
    let (s, c, st) = (d.s, d.c, v.ai[0].state);
    let needs = matches!(st, State::NoLogin | State::Expired);
    if ai_empty(v) {
        let sub = if needs { t("Entre no Claude Code para ver os limites.", "Sign in to Claude Code to see the limits.", "Inicia sesión en Claude Code para ver los límites.") } else if st == State::Reading { "" } else { ai_battery::state_text(st, 0) };
        d.empty(x, y, w, 160.0, AI, if st == State::Reading { t("Lendo o uso…", "Reading usage…", "Leyendo el uso…") } else { t("Sem dados de uso", "No usage data", "Sin datos de uso") }, sub, needs);
        if needs { d.button(Some(SIGN), ai_notch::sign_in_text(), x + w / 2.0, y + 105.0 * s, None, true); }
        return;
    }
    let (left, g) = (ai_notch::shows_left(), 10.0 * s);
    let cw = (w - g) / 2.0;
    for (i, a) in v.ai.iter().enumerate() {
        let cx = x + i as f32 * (cw + g);
        let (tx, tw, u) = (cx + 102.0 * s, cw - 116.0 * s, used(a));
        let r = rect(cx, y, cx + cw, y + 108.0 * s);
        let click = i == 0 && u.is_none() && needs;
        let hot = if click { d.hit(SIGN, r) } else { 0.0 };
        d.card(r, 16.0 * s, hot);
        let small = |d: &Pen, t: &str, dy: f32| d.text(t, tx, y + dy * s, tw, 16.0, 12.0, c.text2, NORMAL, LEFT);
        ai_notch::ring(d.p, cx + 52.0 * s, y + 54.0 * s, 33.0 * s, 6.0 * s, u.unwrap_or(0.0), d.k(c.track, 1.0), d.k(u.map_or(c.track, |u| level(c, u)), 1.0));
        d.text(&u.map_or("—".into(), ai_notch::shown_pct), cx + 14.0 * s, y + 16.0 * s, 76.0 * s, 76.0, 17.0, if u.is_some() { c.text } else { c.text2 }, MEDIUM, CENTER);
        d.text(ai_battery::NAMES[i], tx, y + 10.0 * s, tw, 20.0, 14.0, c.text, MEDIUM, LEFT);
        if u.is_none() { d.p.paragraph(if click { ai_notch::sign_in_text() } else { ai_battery::state_text(a.state, i) }, tx, y + 34.0 * s, tw, 12.0, d.k(if click { c.text } else { c.text2 }, 1.0), Para::default()); continue; }
        small(d, if left { t("Limite de 5 h · restante", "5-hour limit · left", "Límite de 5 h · restante") } else { t("Limite de 5 h · usado", "5-hour limit · used", "Límite de 5 h · usado") }, 31.0);
        small(d, &capital(&ai_battery::reset_text(a.h5.reset)), 47.0);
        if let Some(uw) = a.week.pct {
            d.bar(tx, y + 70.0 * s, tw, uw / 100.0, level(c, uw));
            small(d, &format!("{} {}", t("Semanal", "Weekly", "Semanal"), ai_notch::shown_pct(uw)), 79.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn abas_e_blocos() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        assert_eq!(blocks(), [0, 1, 2]);
        toggle_block(5); // já há 3
        toggle_block(1);
        toggle_block(5);
        assert_eq!((blocks(), read_str("IslandBlocks", "")), (vec![0, 2, 5], "hora;musica;ia".into()));
        for i in 0..5 { toggle_tab(i); }
        assert!(tab_on(4) && !tab_on(0)); // a última não sai
    }
    #[test]
    fn textos_curtos() {
        vizu_core::i18n::set_override(Some(Lang::Pt));
        assert_eq!((day_short(3), day_short(6), capital("março"), capital("")), ("Qua".into(), "Sáb".into(), "Março".into(), "".into()));
        assert_eq!([dur_text(45), dur_text(60), dur_text(65)], ["45 min", "1 h", "1 h 05"]);
    }
}
