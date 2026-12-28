//! Fonte: Clock.inc.h (DesignThumbsClock: hora, botões, Pomodoro, Roubo de Tempo). Dono: B. O histórico está em clock/theft.rs.
mod theft;
use crate::{agenda, app, widgets::kit::*, win::{self, Window, HANDLED}};
use std::cell::{Cell, RefCell};
use vizu_core::{canvas::Canvas, config::lite, dib::Dib, error::{Error, Res}, fonts, i18n::t, reg::*, text::{from_wide, hs, wide_z}, ui::*};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::*, DirectWrite::*, Gdi::*}, System::{Diagnostics::Debug::MessageBeep, SystemInformation::*, WindowsProgramming::MulDiv}, UI::{Accessibility::*, Controls::{Dialogs::*, WM_MOUSELEAVE}, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

/// Cores do Pomodoro: foco e pausa.
pub const POMO_PAIRS: [[u32; 2]; 3] = [[0x25D366, 0xE0245E], [0x0A84FF, 0x8E8E93], [0xB6FF3B, 0xA855F7]];
/// Foco, pausa e pausa longa, em minutos.
pub const POMO_TIMES: [[u32; 3]; 3] = [[25, 5, 15], [50, 10, 20], [15, 3, 10]];

#[derive(Debug, Clone, PartialEq)]
pub struct Opts {
    /// Mostra a hora. A janela existe com a hora OU com algum botão ligado.
    pub time: bool,
    pub docked: bool,
    pub font: String, pub font_px: u32, pub scale_pct: u32,
    /// Site ou programa que o botão do ChatGPT abre.
    pub app: String,
    pub pomo_times: u32, pub pomo_colors: u32,
    /// OCR inteiro (botão e atalho); `ocr_btn` é só o botão no relógio.
    pub ocr: bool, pub ocr_btn: bool,
    pub clean: bool, pub rec_btn: bool, pub chat: bool, pub theft_on: bool, pub pomo_on: bool, pub agenda_on: bool,
}
thread_local! { static OPTS: RefCell<Option<Opts>> = const { RefCell::new(None) }; }

fn read() -> Opts {
    let full = !lite(); // Lite: sem relógio (o OCR fica, pelo atalho)
    Opts {
        time: full && read_bool("ClockOn", false), docked: read_bool("ClockDocked", false),
        font: read_str("ClockFont", "Bahnschrift"), font_px: read_dword("ClockSize", 38).clamp(18, 96), scale_pct: match read_dword("ClockScale", 70) { v @ (100 | 90) => v, _ => 70 },
        app: read_str("ClockApp", "https://chatgpt.com"), pomo_times: read_dword("PomoTimes", 0).min(2), pomo_colors: read_dword("PomoColors", 0).min(2),
        ocr: read_bool("OcrOn", true), ocr_btn: read_bool("ClockOcr", true), clean: full && read_bool("ClockClean", true), rec_btn: full && read_bool("ClockRec", true),
        chat: read_bool("ClockChat", true), theft_on: read_bool("ClockTheft", true), pomo_on: read_bool("ClockPomo", true), agenda_on: read_bool("ClockAgenda", true),
    }
}
pub fn opts() -> Opts { OPTS.with_borrow_mut(|o| o.get_or_insert_with(read).clone()) }
/// Muda e grava no registro as chaves que mudaram. Não mexe na janela: depois chame sync() ou render().
pub fn update(f: impl FnOnce(&mut Opts)) {
    let old = opts();
    let mut n = old.clone();
    f(&mut n);
    for (key, a, b) in [
        ("ClockOn", old.time, n.time), ("ClockDocked", old.docked, n.docked), ("OcrOn", old.ocr, n.ocr), ("ClockOcr", old.ocr_btn, n.ocr_btn), ("ClockClean", old.clean, n.clean),
        ("ClockRec", old.rec_btn, n.rec_btn), ("ClockChat", old.chat, n.chat), ("ClockTheft", old.theft_on, n.theft_on), ("ClockPomo", old.pomo_on, n.pomo_on), ("ClockAgenda", old.agenda_on, n.agenda_on),
    ] { if a != b { write_dword(key, b as u32); } }
    for (key, a, b) in [("ClockSize", old.font_px, n.font_px), ("ClockScale", old.scale_pct, n.scale_pct), ("PomoTimes", old.pomo_times, n.pomo_times), ("PomoColors", old.pomo_colors, n.pomo_colors)] {
        if a != b { write_dword(key, b); }
    }
    for (key, a, b) in [("ClockFont", &old.font, &n.font), ("ClockApp", &old.app, &n.app)] { if a != b { write_str(key, b); } }
    OPTS.set(Some(n));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase { Focus, Break, LongBreak }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pomodoro { pub phase: Phase, pub paused: bool, pub left_ms: u64, pub total_ms: u64 }

#[derive(Clone, Copy, Default)]
struct State {
    wnd: Option<HWND>,
    phase: Option<Phase>,
    /// Focos concluídos no ciclo.
    done: u32,
    paused: bool, end: u64, total: u64, left: u64,
    /// Roubo de Tempo em andamento: GetTickCount64 e a hora do começo.
    theft: Option<(u64, SYSTEMTIME)>,
    hot: Option<Btn>, last_sec: u32, rects: [Rect; 7],
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Btn { Agenda, Theft, Pomo, App, Ocr, Clean, Rec }
const BTNS: [Btn; 7] = [Btn::Agenda, Btn::Theft, Btn::Pomo, Btn::App, Btn::Ocr, Btn::Clean, Btn::Rec];
thread_local! {
    static ST: Cell<State> = Cell::default();
    static HOOKS: Cell<[HWINEVENTHOOK; 3]> = Cell::default();
}
fn upd(f: impl FnOnce(&mut State)) -> State { let mut s = ST.get(); f(&mut s); ST.set(s); s }
fn tick() -> u64 { unsafe { GetTickCount64() } }
pub fn window() -> Option<HWND> { ST.get().wnd }

// ---------- Pomodoro ----------
impl State {
    fn left(&self, now: u64) -> u64 { if self.phase.is_none() { 0 } else if self.paused { self.left } else { self.end.saturating_sub(now) } }
    fn start(&mut self, p: Phase, times: usize, now: u64) {
        self.total = POMO_TIMES[times][p as usize] as u64 * 60000;
        (self.phase, self.paused, self.end) = (Some(p), false, now + self.total);
    }
    fn stop(&mut self) { (self.phase, self.paused, self.done) = (None, false, 0); }
    /// A cada 4 focos, a pausa longa.
    fn skip(&mut self, times: usize, now: u64) {
        let next = if self.phase == Some(Phase::Focus) { self.done += 1; if self.done.is_multiple_of(4) { Phase::LongBreak } else { Phase::Break } } else { Phase::Focus };
        self.start(next, times, now);
    }
    fn toggle(&mut self, times: usize, now: u64) {
        if self.phase.is_none() { self.done = 0; self.start(Phase::Focus, times, now); }
        else if self.paused { (self.paused, self.end) = (false, now + self.left); }
        else { (self.left, self.paused) = (self.left(now), true); }
    }
}
fn times() -> usize { opts().pomo_times.min(2) as usize }
pub fn pomodoro() -> Option<Pomodoro> { let s = ST.get(); Some(Pomodoro { phase: s.phase?, paused: s.paused, left_ms: s.left(tick()), total_ms: s.total }) }
fn pomo_tick() {
    let s = ST.get();
    if s.phase.is_none() || s.paused || s.left(tick()) > 0 { return; }
    unsafe { let _ = MessageBeep(MB_ICONASTERISK); }
    upd(|s| s.skip(times(), tick()));
}
/// Começa o foco; já contando, pausa ou continua (o botão do relógio e o atalho).
pub fn pomodoro_toggle() -> Res<()> { upd(|s| s.toggle(times(), tick())); sync(); Ok(()) }
pub fn pomodoro_stop() { upd(State::stop); sync(); }

// ---------- Roubo de Tempo ----------
pub fn theft_running() -> bool { ST.get().theft.is_some() }
/// Começa a contar, ou para e guarda no histórico (ToggleTheft).
pub fn toggle_theft() -> Res<()> {
    let Some((start, wall)) = ST.get().theft else { upd(|s| s.theft = Some((tick(), unsafe { GetLocalTime() }))); return Ok(()) };
    upd(|s| s.theft = None);
    let sec = (tick() - start) / 1000;
    if sec < 1 { return Ok(()); }
    theft::append(&wall, sec as i64)
}
pub fn open_theft_history() -> Res<()> { theft::open(window()) }
/// Guarda o Roubo de Tempo em andamento e para o Pomodoro.
pub fn stop_all() {
    if theft_running() { app::show(toggle_theft()); }
    if pomodoro().is_some() { pomodoro_stop(); }
}

// ---------- desenho ----------
fn draw(o: &Opts, st: &State, tb: Option<RECT>) -> Res<(Dib, [Rect; 7])> {
    let mut th = (*app::theme()).clone();
    let mut s = unsafe { GetDpiForSystem() } as f32 / 96.0 * o.scale_pct as f32 / 100.0;
    if let Some(t) = tb { // cabe na altura da barra de tarefas e segue a cor dela
        s = (t.bottom - t.top) as f32 * 0.82 / 64.0;
        th.dark = win::taskbar_dark();
        (th.text, th.text2) = if th.dark { (rgba(0xFFFFFF, 0.95), rgba(0xFFFFFF, 0.6)) } else { (rgb(0x1D1D1F), rgba(0, 0.55)) };
        th.icon = th.text;
    }
    let (docked, now, sec_now) = (tb.is_some(), tick(), agenda::now_sec());
    let (h, m, fpx) = (64.0 * s, if docked { 0.0 } else { 14.0 * s }, o.font_px as f32);
    let pc = st.phase.map(|p| POMO_PAIRS[o.pomo_colors.min(2) as usize][(p != Phase::Focus) as usize]);

    // largura fixa dos dígitos (nada pula quando o ":" pisca)
    let (mut w2, mut wc) = (fpx * 1.2 * s, fpx * 0.36 * s);
    let digits = |px: f32| fonts::format(&o.font, SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, px * s);
    if let Ok(f) = digits(fpx) {
        let measure = |t: &str| unsafe {
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = fonts::dwrite().and_then(|d| d.CreateTextLayout(&hs(t), &f, 4000.0, 400.0)).and_then(|l| l.GetMetrics(&mut m));
            m.widthIncludingTrailingWhitespace
        };
        let (a, b, c) = (measure("00"), measure("88"), measure(":"));
        if a > 0.0 { w2 = a.max(b) + 2.0 * s; }
        if c > 0.0 { wc = c + 2.0 * s; }
    }
    let (time_w, chip, gap) = (2.0 * w2 + wc, 40.0 * s, 6.0 * s);
    let theft_w = if st.theft.is_some() { 104.0 * s } else { chip };
    let (show_time, show_tri, ocr) = (pc.is_some() || o.time, pc.is_some() || (o.time && o.agenda_on), o.ocr && o.ocr_btn); // sem a hora, só os botões
    let opt = |on: bool, w: f32| if on { w } else { 0.0 };
    let width = 14.0 * s + opt(show_tri, 32.0 * s) + opt(show_time, time_w + 12.0 * s) + opt(o.theft_on, theft_w + gap) + opt(o.pomo_on, chip + gap)
        + if pc.is_some() || o.chat { chip } else { -gap } + opt(o.clean, gap + chip) + opt(ocr, gap + chip) + opt(o.rec_btn, gap + chip) + 10.0 * s;
    let cv = Canvas::new((width + 2.0 * m) as u32, (h + 2.0 * m) as u32)?;
    let rt = cv.rt.clone();
    unsafe { rt.Clear(None); rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); }
    let mut p = Painter::new(&rt, &th, s)?;
    let (card, rad) = (rect(m, m, m + width, m + h), 22.0 * s);
    if !docked && !th.neon { p.shadow(card, rad); } // Crispy: sem sombra atrás do cartão
    if th.neon && !docked { p.card(card, rad, 0); } // Crispy: degradê e borda em degradê (Foco/Pausa põem o contorno por cima)
    else {
        p.fill(card, rad, if docked { rgba(0, 0.006) } // quase invisível: a barra de tarefas aparece por trás (e o clique funciona)
            else if th.classic { rgb(0x4A4F57) } else if th.dark { rgba(0x161618, 0.94) } else { rgba(0xFAFAFC, 0.95) });
    }
    if let Some(pc) = pc {
        p.fill(card, rad, rgba(pc, 0.15));
        if st.phase == Some(Phase::Focus) && !st.paused { for i in (1..=3).rev() { let g = i as f32 * 2.2 * s; p.stroke(grow(card, g), rad + g, rgba(pc, 0.08 * (4 - i) as f32), 1.6 * s); } }
        p.stroke(card, rad, rgba(pc, 0.9), s);
        // barra de progresso embaixo, recortada pelo cartão
        let prog = 1.0 - st.left(now) as f32 / st.total.max(1) as f32;
        unsafe {
            let clip = d2d()?.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: card, radiusX: rad, radiusY: rad })?;
            clipped(&rt, &clip.into(), || p.fill(rect(card.left, card.bottom - 3.0 * s, card.left + (card.right - card.left) * prog, card.bottom), 0.0, rgb(pc)));
        }
    } else if !docked && !th.neon { p.stroke(card, rad, th.stroke, s); }

    let (mut x, cy) = (card.left + 14.0 * s, (card.top + card.bottom) / 2.0);
    let (hot_bg, chip_bg) = if th.classic { (rgb(0x5C6472), rgba(0x23272E, 0.55)) } else if th.neon { (rgba(neon_color(), 0.18), rgba(0xFFFFFF, 0.03)) } else if th.dark { (rgba(0xFFFFFF, 0.14), rgba(0xFFFFFF, 0.04)) } else { (rgba(0, 0.09), rgba(0, 0.03)) };
    let is_hot = |b: Btn| st.hot == Some(b);
    let ico = |b: Btn| if is_hot(b) { th.icon } else { fade(th.icon, 0.55) }; // apagado em repouso
    let mut rects = [Rect::default(); 7];
    // 1) ícone da esquerda: agenda (triângulo) ou fase do Pomodoro
    if show_tri {
        let r = rect(x - 6.0 * s, cy - 16.0 * s, x + 26.0 * s, cy + 16.0 * s);
        rects[0] = r;
        if is_hot(Btn::Agenda) { if th.neon { p.neon(r, 10.0 * s, 0.7); } p.fill(r, 10.0 * s, hot_bg); }
        let q = rect(x, cy - 10.0 * s, x + 20.0 * s, cy + 10.0 * s);
        match pc {
            Some(pc) => p.feather_icon(if st.phase == Some(Phase::Focus) { "target" } else { "coffee" }, q, 19.0 * s, rgb(pc)),
            None => p.feather_icon("alert-triangle", q, 19.0 * s, if agenda::next().is_some() { rgb(0xFF3B30) } else { th.text2 }),
        }
        x += 32.0 * s;
    }
    // 2) hora, ou contagem do Pomodoro
    if show_time {
        let (at, second) = sec_now;
        let (a, b) = if pc.is_some() { let l = st.left(now).div_ceil(1000); (l / 60 % 100, l % 60) } else { let m = at.rem_euclid(agenda::DAY) as u64; (m / 60, m % 60) };
        let dig = if th.neon { rgb(neon_color()) } else { th.text };
        let (mut ty, mut size) = (cy, fpx);
        if let (Some(pc), Some(phase)) = (pc, st.phase) { // rótulo pequeno acima
            let halt = if st.paused { "  ‖" } else { "" };
            let label = match phase {
                Phase::Focus => format!("{} · {}/4{halt}", t("FOCO", "FOCUS", "ENFOQUE"), st.done % 4 + 1),
                Phase::Break => format!("{}{halt}", t("PAUSA", "BREAK", "PAUSA")),
                Phase::LongBreak => format!("{}{halt}", t("PAUSA LONGA", "LONG BREAK", "PAUSA LARGA")),
            };
            p.text(&label, rect(x, card.top + 8.0 * s, x + time_w, card.top + 20.0 * s), 9.5, rgb(pc), BOLD, CENTER);
            (ty, size) = (cy + 6.0 * s, fpx * 0.82);
        }
        let f = digits(size)?;
        unsafe { f.SetTextAlignment(CENTER)?; f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?; f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?; }
        let put = |t: &str, l: f32, r: f32, up: f32, c: Color| if let Some(b) = p.brush(c) { unsafe { rt.DrawText(&hs(t), &f, &rect(l, ty - h / 2.0 - up, r, ty + h / 2.0 - up), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); } };
        put(&format!("{a:02}"), x, x + w2, 0.0, dig);
        put(":", x + w2, x + w2 + wc, 2.0 * s, Color { a: if second % 2 == 0 || pc.is_some() { 0.55 } else { 0.18 }, ..dig }); // pisca a cada segundo
        put(&format!("{b:02}"), x + w2 + wc, x + time_w, 0.0, dig);
        x += time_w + 12.0 * s;
    }
    // 3) botões: caveira (roubo de tempo), Pomodoro/pausa, atalho/parar, Limpeza, OCR, gravar
    let mut place = |b: Btn, w: f32| { let r = rect(x, cy - chip / 2.0, x + w, cy + chip / 2.0); x += w + gap; rects[b as usize] = r; r };
    let base = |b: Btn, r: Rect| {
        if th.neon && is_hot(b) { p.neon(r, chip / 2.0, 0.7); }
        p.fill(r, chip / 2.0, if is_hot(b) { hot_bg } else { chip_bg });
        if th.neon { p.stroke(r, chip / 2.0, if is_hot(b) { th.accent } else { rgba(0xFFFFFF, 0.06) }, 1.0); }
    };
    let mut button = |b: Btn, icon: &str, size: f32| { let r = place(b, chip); base(b, r); p.filled_icon(icon, r, size * s, ico(b)); r };
    match st.theft {
        _ if !o.theft_on => {}
        None => { button(Btn::Theft, "skull", 23.0); }
        Some((start, _)) => {
            let r = place(Btn::Theft, theft_w);
            for i in (1..=3).rev() { let g = i as f32 * 1.8 * s; p.stroke(grow(r, g), chip / 2.0 + g, rgba(0xFF3B5C, 0.09 * (4 - i) as f32), 1.4 * s); }
            p.fill(r, chip / 2.0, rgba(0xFF3B5C, if is_hot(Btn::Theft) { 0.26 } else { 0.16 }));
            p.stroke(r, chip / 2.0, rgb(0xFF3B5C), s);
            p.filled_icon("skull", rect(r.left + 8.0 * s, r.top, r.left + 30.0 * s, r.bottom), 19.0 * s, rgb(0xFF3B5C));
            p.text(&duration(((now - start) / 1000) as i64), rect(r.left + 30.0 * s, r.top, r.right - 10.0 * s, r.bottom), 13.0, rgb(0xFF7A8F), BOLD, CENTER);
        }
    }
    let mut button = |b: Btn, icon: &str, size: f32| { let r = place(b, chip); base(b, r); p.filled_icon(icon, r, size * s, ico(b)); r };
    if let Some(pc) = pc { // o atalho vira o botão de parar
        if o.pomo_on {
            let r = place(Btn::Pomo, chip);
            p.fill(r, chip / 2.0, rgba(pc, if is_hot(Btn::Pomo) { 0.8 } else { 1.0 }));
            let light = (pc >> 16 & 255) * 3 + (pc >> 8 & 255) * 6 + (pc & 255) > 1700; // ícone legível sobre a cor
            p.feather_icon(if st.paused { "play" } else { "pause" }, r, 16.0 * s, rgb(if light { 0x0B0B0C } else { 0xFFFFFF }));
        }
        let r = place(Btn::App, chip);
        base(Btn::App, r);
        p.feather_icon("square", r, 16.0 * s, th.icon);
    } else {
        if o.pomo_on { button(Btn::Pomo, "timer", 23.0); }
        if o.chat { button(Btn::App, "chat-ai", 23.0); }
    }
    let mut button = |b: Btn, icon: &str, size: f32| { let r = place(b, chip); base(b, r); p.filled_icon(icon, r, size * s, ico(b)); r };
    if o.clean { button(Btn::Clean, "broom", 23.0); }
    if ocr { button(Btn::Ocr, "scan-text", 22.0); }
    if o.rec_btn { // bolinha vermelha
        let r = place(Btn::Rec, chip);
        base(Btn::Rec, r);
        let (k, mx, my) = (7.0 * s, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        p.fill(rect(mx - k, my - k, mx + k, my + k), k, rgba(0xFF3B30, if is_hot(Btn::Rec) { 1.0 } else { 0.85 }));
    }
    drop(p);
    Ok((cv.finish()?, rects))
}
pub fn render() {
    let (o, Some(h)) = (opts(), window()) else { return };
    let tb = if o.docked { win::taskbar_rect() } else { None };
    let Ok((d, rects)) = draw(&o, &ST.get(), tb) else { return };
    upd(|s| s.rects = rects);
    let r = win::window_rect(h);
    let (mut x, mut y) = (r.left, r.top);
    if let Some(t) = tb { // trilho da barra de tarefas: centralizado na altura, dentro da largura
        y = t.top + (t.bottom - t.top - d.size().cy) / 2;
        x = x.min(t.right - d.size().cx - 4).max(t.left + 4);
    }
    win::present(h, &d, x, y, 255);
}

// ---------- janela ----------
fn default_pos(h: HWND) { // canto inferior direito, acima da barra de tarefas
    let (a, r) = (work_area(), win::window_rect(h));
    move_to(h, a.right - (r.right - r.left) - 8, a.bottom - (r.bottom - r.top) - 8);
}
/// Posição guardada, se ainda estiver em algum monitor.
fn saved_pos(kx: &str, ky: &str) -> Option<(i32, i32)> {
    let (x, y) = (read_dword(kx, NO_POS), read_dword(ky, NO_POS));
    (x != NO_POS && on_monitor(x as i32, y as i32)).then_some((x as i32, y as i32))
}
const NO_POS: u32 = 0x8000_0000;

fn menu(h: HWND) {
    let (o, running) = (opts(), ST.get().phase.is_some());
    let sizes = [100u32, 90, 70];
    let names = sizes.map(|v| format!("{v}%"));
    let mut v = vec![
        item(1, "Agenda…"), item(2, t("Histórico do roubo de tempo…", "Time theft history…", "Historial del robo de tiempo…")), Entry::Line,
        item(3, if running { t("Parar Pomodoro", "Stop Pomodoro", "Detener Pomodoro") } else { t("Iniciar Pomodoro", "Start Pomodoro", "Iniciar Pomodoro") }),
    ];
    if running { v.push(item(4, t("Pular fase", "Skip phase", "Saltar fase"))); }
    v.extend([
        Entry::Line, item(5, t("Fonte do relógio…", "Clock font…", "Fuente del reloj…")), item(6, t("Aplicativo do botão…", "Button app…", "Aplicación del botón…")),
        check(10, t("Anexar à barra de tarefas", "Attach to the taskbar", "Anclar a la barra de tareas"), o.docked),
        Entry::Sub(t("Tamanho", "Size", "Tamaño"), (0..3).map(|i| check(20 + i, &names[i], o.scale_pct == sizes[i])).collect()),
    ]);
    if !o.docked { v.push(item(7, t("Voltar ao canto", "Back to the corner", "Volver a la esquina"))); }
    v.extend([item(8, t("Configurações", "Settings", "Configuración")), item(9, t("Ocultar relógio", "Hide clock", "Ocultar reloj"))]);
    match popup(h, &v) {
        1 => app::show(agenda::open()),
        2 => app::show(open_theft_history()),
        3 => { upd(|s| if s.phase.is_some() { s.stop() } else { s.toggle(times(), tick()) }); }
        4 => { upd(|s| s.skip(times(), tick())); }
        5 => match pick_font(h, &FontChoice { face: o.font.clone(), px: o.font_px, weight: 600, italic: false }) {
            Ok(Some(f)) => update(|o| (o.font, o.font_px) = (f.face, f.px)),
            r => app::show(r.map(|_| ())),
        },
        6 => {
            if let Some(f) = pick_file(h, "Aplicativos (*.exe)|*.exe|Todos (*.*)|*.*", None) { update(|o| o.app = f.to_string_lossy().into()); }
            else if message_box(Some(h), t("Voltar a abrir o ChatGPT no botão?", "Go back to opening ChatGPT from the button?", "¿Volver a abrir ChatGPT con el botón?"), MB_YESNO | MB_ICONQUESTION) == IDYES { update(|o| o.app = "https://chatgpt.com".into()); }
        }
        7 => default_pos(h),
        8 => app::show(crate::settings::open()),
        9 => return enable(false),
        10 => return dock(!o.docked),
        c @ 20..=22 => update(|o| o.scale_pct = sizes[c - 20]),
        _ => {}
    }
    render();
}
fn click(b: Btn) {
    match b {
        Btn::Agenda => if opts().agenda_on { app::show(agenda::open()); },
        Btn::Theft => app::show(toggle_theft()),
        Btn::Pomo => { upd(|s| s.toggle(times(), tick())); }
        Btn::App => if ST.get().phase.is_some() { upd(State::stop); } else { win::open(&opts().app, ""); },
        Btn::Ocr => return app::show(crate::ocr_ui::start()),
        Btn::Clean => return app::show(crate::clean_ui::open()),
        Btn::Rec => return app::show(crate::record_ui::open_bar()),
    }
    render();
}

// Anexado à barra: quando o Windows traz a barra de tarefas para a frente (Win+D, trocar de janela, print, Alt+Tab...)
// ela cobriria a caixa até o próximo segundo. A caixa volta para cima na hora, por eventos do Windows, e só quando a barra
// está mesmo por cima dela (sem isso, o próprio SetWindowPos geraria eventos sem fim).
pub fn covered(h: HWND) -> bool {
    let me = win::window_rect(h);
    let mut next = unsafe { GetWindow(h, GW_HWNDPREV) };
    while let Ok(w) = next {
        let r = win::window_rect(w);
        if win::visible(w) && r.left < me.right && r.right > me.left && r.top < me.bottom && r.bottom > me.top && matches!(win::class_of(w).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") { return true; } // menus e dicas por cima continuam por cima
        next = unsafe { GetWindow(w, GW_HWNDPREV) };
    }
    false
}
fn raise() {
    if let Some(h) = window().filter(|h| opts().docked && win::visible(*h) && covered(*h)) { unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
}
unsafe extern "system" fn z_event(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) { let _ = std::panic::catch_unwind(raise); }
fn hooks(on: bool) {
    for k in HOOKS.take() { if !k.is_invalid() { unsafe { let _ = UnhookWinEvent(k); } } }
    if on { HOOKS.set(order_hooks(z_event)); }
}
/// Avisa quando a ordem das janelas pode ter mudado (os widgets anexados também usam).
pub fn order_hooks(f: unsafe extern "system" fn(HWINEVENTHOOK, u32, HWND, i32, i32, u32, u32)) -> [HWINEVENTHOOK; 3] {
    [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND), (EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER)]
        .map(|(a, b)| unsafe { SetWinEventHook(a, b, None, Some(f), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) })
}
/// Acorda só na virada do segundo: sem tique de 200 ms parado.
fn set_timer(h: HWND) { let now = tick(); win::timer(h, 1, (now.div_ceil(1000) * 1000 - now + 1).min(1000) as u32); }

struct Wnd;
impl Window for Wnd {
    const CLASS: PCWSTR = w!("DesignThumbsClock");
    fn message(h: HWND, m: u32, _wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let hit_at = |p| { let r = ST.get().rects; BTNS.into_iter().find(|b| hit(&r[*b as usize], p)) };
        match m {
            WM_TIMER => {
                pomo_tick();
                let sec = agenda::now_sec().1;
                if sec != ST.get().last_sec {
                    upd(|s| s.last_sec = sec);
                    raise(); // rede de segurança; os eventos fazem isso na hora
                    render();
                    if opts().agenda_on { agenda::check_reminders(); }
                }
                set_timer(h);
            }
            WM_MOUSEMOVE => {
                let hot = hit_at(win::point(lp));
                if hot != ST.get().hot { upd(|s| s.hot = hot); render(); }
                track_leave(h);
            }
            WM_MOUSELEAVE => { upd(|s| s.hot = None); render(); }
            WM_SETCURSOR => { win::set_cursor(if ST.get().hot.is_some() { IDC_HAND } else { IDC_SIZEALL }); return Some(LRESULT(1)); }
            WM_LBUTTONDOWN => match hit_at(win::point(lp)) {
                Some(b) => click(b),
                None => unsafe { let _ = ReleaseCapture(); SendMessageW(h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), None); }, // arrastar
            },
            WM_RBUTTONUP => menu(h),
            WM_MOVING => {
                let t = if opts().docked { win::taskbar_rect() } else { None }?;
                let r = unsafe { &mut *(lp.0 as *mut RECT) };
                let (w, ht) = (r.right - r.left, r.bottom - r.top);
                r.top = t.top + (t.bottom - t.top - ht) / 2;
                r.bottom = r.top + ht;
                if r.left < t.left + 4 { r.left = t.left + 4; r.right = r.left + w; }
                if r.right > t.right - 4 { r.right = t.right - 4; r.left = r.right - w; }
                return Some(LRESULT(1));
            }
            WM_EXITSIZEMOVE => {
                let r = win::window_rect(h);
                if opts().docked { write_dword("DockX", r.left as u32); } else { write_dword("ClockX", r.left as u32); write_dword("ClockY", r.top as u32); }
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => { render(); return None; }
            WM_DESTROY => { upd(|s| (s.wnd, s.hot) = (None, None)); return None; }
            _ => return None,
        }
        HANDLED
    }
}

/// Na abertura: relê os ajustes e mostra a janela, se houver o que mostrar.
pub fn load() { OPTS.set(Some(read())); sync(); }
/// Liga ou desliga a HORA; a janela continua enquanto houver algum botão.
pub fn enable(on: bool) { update(|o| o.time = on); sync(); }
/// Cria ou fecha a janela conforme os ajustes (ClockSync): os botões funcionam sem a hora.
pub fn sync() {
    if lite() { return; }
    let (o, s) = (opts(), ST.get());
    let on = o.time || o.theft_on || o.pomo_on || o.chat || o.clean || (o.ocr && o.ocr_btn) || o.rec_btn || s.phase.is_some() || s.theft.is_some();
    match s.wnd {
        Some(_) if on => render(),
        Some(h) => {
            if o.docked { tray_clock(false); }
            hooks(false);
            win::kill_timer(h, 1);
            destroy(h);
        }
        None if on => app::show(create()),
        None => {}
    }
}
fn create() -> Res<()> {
    let h = layered::<Wnd>(WS_EX_TOPMOST, "Vizu")?;
    upd(|s| s.wnd = Some(h));
    render();
    match saved_pos("ClockX", "ClockY") { Some((x, y)) => move_to(h, x, y), None => default_pos(h) }
    unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
    if opts().docked { dock(true); }
    render();
    set_timer(h);
    hooks(true);
    Ok(())
}

/// Relógio do Windows na bandeja ("Mostrar hora e data na bandeja do sistema", Windows 11): desligado enquanto o do Vizu
/// está na barra, para não ficarem dois; volta ao desanexar, só se fomos nós que desligamos.
fn tray_clock(docking: bool) {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    const NAME: &str = "ShowSystrayDateTimeValue";
    if if docking { dword_at(HKEY_CURRENT_USER, KEY, NAME) == Some(0) } else { read_dword("TrayClockHidden", 0) == 0 } { return; } // já estava desligado pela pessoa
    write_dword("TrayClockHidden", docking as u32);
    set_dword_at(HKEY_CURRENT_USER, KEY, NAME, !docking as u32);
    let what = wide_z("TraySettings");
    unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 1000, None); }
}
/// Anexa à barra de tarefas; também esconde e devolve a hora do Windows na bandeja.
pub fn dock(on: bool) {
    let tb = win::taskbar_rect();
    if on && tb.is_none() {
        message_box(window(), t("A barra de tarefas precisa estar na horizontal (embaixo ou em cima).", "The taskbar must be horizontal (bottom or top).", "La barra de tareas debe estar en horizontal."), MB_OK | MB_ICONINFORMATION);
        return;
    }
    update(|o| o.docked = on);
    tray_clock(on);
    let Some(h) = window() else { return };
    if let Some(t) = tb.filter(|_| on) {
        let x = match read_dword("DockX", NO_POS) { NO_POS => t.left + 8, x => x as i32 };
        unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, t.top, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
    } else if let Some((x, y)) = saved_pos("ClockX", "ClockY") { move_to(h, x, y); }
    else { render(); default_pos(h); }
    render();
}

#[derive(Debug, Clone, PartialEq)]
pub struct FontChoice { pub face: String, pub px: u32, pub weight: u32, pub italic: bool }
/// Seletor de fonte do Windows; None = cancelou. Também usado pelo WallClock nas Configurações (PickFont).
/// `now.px` = 0: sem escolha de tamanho.
pub fn pick_font(owner: HWND, now: &FontChoice) -> Res<Option<FontChoice>> {
    unsafe {
        let dc = GetDC(None);
        let dpi = GetDeviceCaps(Some(dc), LOGPIXELSY);
        let mut lf = LOGFONTW { lfHeight: if now.px != 0 { -MulDiv(now.px as i32, dpi, 96) } else { -16 }, lfWeight: now.weight as i32, lfItalic: now.italic as u8, lfCharSet: DEFAULT_CHARSET, ..Default::default() }; // outro charset deixa o "Exemplo" vazio e algumas fontes sem seleção
        for (d, c) in lf.lfFaceName[..31].iter_mut().zip(now.face.encode_utf16()) { *d = c; }
        let mut cf = CHOOSEFONTW { lStructSize: size_of::<CHOOSEFONTW>() as u32, hwndOwner: owner, lpLogFont: &mut lf, hDC: dc, Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_NOSCRIPTSEL | CF_NOVERTFONTS, ..Default::default() };
        if now.px == 0 { cf.Flags |= CF_NOSIZESEL; }
        let ok = ChooseFontW(&mut cf).as_bool();
        let error = if ok { COMMON_DLG_ERRORS::default() } else { CommDlgExtendedError() };
        ReleaseDC(None, dc);
        if error.0 != 0 { return Err(Error::msg(format!("ChooseFont: {}", error.0))); }
        Ok(ok.then(|| FontChoice {
            face: from_wide(&lf.lfFaceName), px: if now.px == 0 { 0 } else { MulDiv(lf.lfHeight.abs(), 96, dpi).clamp(18, 96) as u32 },
            weight: if lf.lfWeight == 0 { 400 } else { lf.lfWeight as u32 }, italic: lf.lfItalic != 0,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ajustes_gravam_so_o_que_mudou() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        write_dword("ClockSize", 500);
        write_dword("ClockScale", 80);
        OPTS.set(None);
        let o = opts();
        assert_eq!((o.time, o.font_px, o.scale_pct, o.font.as_str(), o.ocr), (false, 96, 70, "Bahnschrift", true));
        update(|o| { o.chat = false; o.app = "https://claude.ai".into(); });
        assert_eq!((read_dword("ClockChat", 9), read_dword("ClockTheft", 9), read_str("ClockApp", "")), (0, 9, "https://claude.ai".into()));
        assert_eq!(read(), opts());
    }
    #[test]
    fn ciclo_do_pomodoro() {
        let mut s = State::default();
        s.toggle(0, 1000);
        assert_eq!((s.phase, s.left(1000), s.total), (Some(Phase::Focus), 25 * 60000, 25 * 60000));
        s.toggle(0, 61000); // pausa
        assert_eq!((s.paused, s.left(999_999)), (true, 24 * 60000));
        s.toggle(0, 100_000);
        assert_eq!((s.paused, s.left(100_000)), (false, 24 * 60000));
        let mut seen = vec![];
        for _ in 0..8 { s.skip(0, 0); seen.push(s.phase.unwrap()); }
        use Phase::*;
        assert_eq!(seen, [Break, Focus, Break, Focus, Break, Focus, LongBreak, Focus]);
        assert_eq!((s.done, s.left(u64::MAX)), (4, 0));
        s.stop();
        assert_eq!((s.phase, s.done, s.left(0)), (None, 0, 0));
    }
    #[test]
    fn desenha_todas_as_caixas() {
        let _com = vizu_core::win::Com::sta();
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        let mut o = read();
        let base = draw(&o, &State::default(), None).unwrap();
        o.time = true;
        let time = draw(&o, &State::default(), None).unwrap();
        assert!(time.0.w > base.0.w && base.1[Btn::Agenda as usize].right == 0.0 && time.1[Btn::Agenda as usize].right > 0.0);
        let mut s = State { theft: Some((tick(), SYSTEMTIME::default())), ..Default::default() };
        s.toggle(0, tick());
        let run = draw(&o, &s, Some(RECT { left: 0, top: 0, right: 1920, bottom: 48 })).unwrap();
        assert!(run.0.pixels().iter().any(|b| *b != 0) && run.1.iter().all(|r| r.right > r.left));
        (o.theft_on, o.pomo_on, o.chat, o.clean, o.ocr, o.rec_btn) = (false, false, false, false, false, false);
        assert!(draw(&o, &State::default(), None).unwrap().1[1..].iter().all(|r| r.right == 0.0));
    }
}
