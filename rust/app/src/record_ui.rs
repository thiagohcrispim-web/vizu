//! Fonte: RecordUi.inc.h (barra de gravação, DesignThumbsRecord; aviso em WM_APP+90). Dono: D. O motor é vizu_core::record.
//! A barra nunca aparece no vídeo (WDA_EXCLUDEFROMCAPTURE). Com "Esconder", a caixa do relógio, o cursor e a barra de tarefas também ficam de fora.
use crate::{app, clock, island, toast::{self, Action}, win::{self, Place, Window}};
use std::cell::RefCell;
use vizu_core::{canvas::Canvas, error::Res, fonts, i18n::t, record::{Finished, Options, Recorder}, reg, text::{hs, name_of}, ui::{self, rect, rgb, rgba, Color, Painter, Rect, LEFT, MEDIUM, NORMAL, SEMI_BOLD}, win::{now_ms, take_box, Target}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::{DirectWrite::*, Gdi::*}, UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State { #[default] Idle, Recording { paused: bool, seconds: u64 }, Saving }

const DONE: u32 = WM_APP + 90;
const GO: usize = 1;
const PAUSE: usize = 2;
const STOP: usize = 3;
const SOUND: usize = 4;
const MIC: usize = 5;
const HIDE: usize = 6;
const CLOSE: usize = 7;

#[derive(Default)]
struct Bar {
    wnd: Option<HWND>, rec: Option<Recorder>, saving: bool,
    sound: bool, mic: bool, hide: bool,
    /// A barra ficou fora da captura (Windows 10 2004 ou mais novo).
    excluded: bool,
    /// A caixa do relógio foi marcada para sair da captura.
    clock_hidden: bool,
    hot: usize,
    r: [Rect; 8],
}
impl Bar {
    fn state(&self) -> State { match &self.rec { None => State::Idle, Some(_) if self.saving => State::Saving, Some(r) => State::Recording { paused: r.paused(), seconds: r.seconds() } } }
}
thread_local! { static BAR: RefCell<Bar> = RefCell::default(); }
fn with<R>(f: impl FnOnce(&mut Bar) -> R) -> R { BAR.with_borrow_mut(f) }

/// Para a ilha.
pub fn state() -> State { with(|b| b.state()) }

fn measure(font: &str, text: &str, size: f32, w: DWRITE_FONT_WEIGHT) -> f32 {
    let m = || -> windows::core::Result<f32> {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { fonts::dwrite()?.CreateTextLayout(&hs(text), &fonts::format(font, w, DWRITE_FONT_STYLE_NORMAL, size)?, 4000.0, 100.0)?.GetMetrics(&mut m)?; }
        Ok(m.widthIncludingTrailingWhitespace)
    };
    m().unwrap_or(0.0)
}
fn time(s: u64) -> String { format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }

struct Draw<'a> { p: Painter<'a>, s: f32, x: f32, cy: f32, gap: f32, hot: usize, hot_bg: Color, chip: Color, off: Color, r: [Rect; 8] }
impl Draw<'_> {
    fn place(&mut self, w: f32) -> Rect { let h = 18.0 * self.s; let r = rect(self.x, self.cy - h, self.x + w, self.cy + h); self.x += w + self.gap; r }
    /// `icon`: None = bolinha vermelha.
    fn button(&mut self, id: usize, w: f32, on: bool, label: &str, icon: Option<&str>) {
        let r = self.place(w);
        if on { self.r[id] = r; }
        let (p, s, cy) = (&self.p, self.s, self.cy);
        p.fill(r, 18.0 * s, if on && self.hot == id { self.hot_bg } else { self.chip });
        let c = if on { p.th.text } else { self.off };
        let ic = rect(r.left + 10.0 * s, cy - 9.0 * s, r.left + 28.0 * s, cy + 9.0 * s);
        match icon { None => { let (k, m) = (6.0 * s, (ic.left + ic.right) / 2.0); p.fill(rect(m - k, cy - k, m + k, cy + k), k, if on { rgb(0xFF3B30) } else { self.off }) } Some(i) => p.feather_icon(i, ic, 15.0 * s, c) }
        p.text(label, rect(ic.right + 4.0 * s, r.top, r.right - 6.0 * s, r.bottom), 13.0, c, MEDIUM, LEFT);
    }
    fn check(&mut self, id: usize, w: f32, on: bool, enabled: bool, label: &str) {
        let r = self.place(w);
        if enabled { self.r[id] = r; }
        let (p, s, cy) = (&self.p, self.s, self.cy);
        if enabled && self.hot == id { p.fill(r, 10.0 * s, self.hot_bg); }
        let (b, c) = (rect(r.left + 6.0 * s, cy - 8.0 * s, r.left + 22.0 * s, cy + 8.0 * s), if enabled { p.th.text } else { p.th.text2 });
        if on { p.fill(b, 4.0 * s, if enabled { p.th.accent } else { p.th.text2 }); p.feather_icon("check", b, 12.0 * s, p.th.on_accent); } else { p.stroke(b, 4.0 * s, c, 1.4 * s); }
        p.text(label, rect(b.right + 6.0 * s, r.top, r.right, r.bottom), 13.0, c, NORMAL, LEFT);
    }
}

fn render() {
    let Some((h, state, sound, mic, hide, hot)) = with(|b| b.wnd.map(|h| (h, b.state(), b.sound, b.mic, b.hide, b.hot))) else { return };
    let (th, s) = (app::theme(), win::scale(h));
    let (going, paused, seconds) = match state { State::Recording { paused, seconds } => (true, paused, seconds), _ => (false, false, 0) };
    let (saving, idle) = (state == State::Saving, state == State::Idle);
    let seconds = if saving { with(|b| b.rec.as_ref().map_or(0, Recorder::seconds)) } else { seconds };
    let (height, m, gap, pad) = (52.0 * s, 14.0 * s, 8.0 * s, 10.0 * s);
    let go = if paused { t("Continuar", "Resume", "Continuar") } else { t("Gravar", "Record", "Grabar") };
    let (pause, stop) = (t("Pausar", "Pause", "Pausar"), if saving { t("Salvando…", "Saving…", "Guardando…") } else { t("Parar", "Stop", "Detener") });
    let checks = [(SOUND, sound, t("Som do computador", "Computer sound", "Sonido del equipo")), (MIC, mic, t("Microfone", "Microphone", "Micrófono")),
        (HIDE, hide, t("Esconder botões, cursor e menu Iniciar", "Hide buttons, cursor and Start menu", "Ocultar botones, cursor y menú Inicio"))];
    // larguras pelo texto (os três idiomas cabem), com a mesma fonte e o mesmo peso do desenho
    let wide = |extra: f32, l: &str| extra * s + measure(&th.font, l, 13.0 * s, MEDIUM);
    let (wg, wp, ws, wt) = (wide(38.0, go), wide(38.0, pause), wide(38.0, stop), measure(&th.font, "00:00:00", 13.5 * s, SEMI_BOLD) + 28.0 * s);
    let wc = checks.map(|c| wide(30.0, c.2));
    let width = pad + wg + gap + wp + gap + ws + gap + wt + gap + s + gap + wc.iter().map(|w| w + gap).sum::<f32>() - gap + if idle { gap + 32.0 * s } else { 0.0 } + pad;
    let (w, ht) = ((width + 2.0 * m) as u32, (height + 2.0 * m) as u32);
    let draw = || -> Res<(vizu_core::dib::Dib, [Rect; 8])> {
        let cv = Canvas::new(w, ht)?;
        unsafe { cv.rt.Clear(Some(&Color::default())); cv.rt.SetTextAntialiasMode(windows::Win32::Graphics::Direct2D::D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); }
        let mut p = Painter::new(&cv.rt, &th, s)?;
        let (card, round, light) = (rect(m, m, m + width, m + height), height / 2.0, th.dark || th.classic);
        if th.neon { p.card(card, round, 0); } else {
            p.shadow(card, round);
            p.fill(card, round, if th.classic { rgb(0x4A4F57) } else if th.dark { rgba(0x161618, 0.96) } else { rgba(0xFAFAFC, 0.97) });
        }
        if going && !paused { p.stroke(card, round, rgba(0xFF3B30, 0.85), 1.2 * s); } else if !th.neon { p.stroke(card, round, th.stroke, s); }
        let tint = |on_dark, on_light| if light { rgba(0xFFFFFF, on_dark) } else { rgba(0, on_light) };
        let mut d = Draw { p, s, x: card.left + pad, cy: (card.top + card.bottom) / 2.0, gap, hot, hot_bg: tint(0.12, 0.08), chip: tint(0.05, 0.04), off: ui::fade(th.text2, 0.45), r: Default::default() };
        d.button(GO, wg, !saving && (!going || paused), go, None);
        d.button(PAUSE, wp, going && !paused, pause, Some("pause"));
        d.button(STOP, ws, going, stop, Some("square"));
        let (r, k, cy) = (d.place(wt), 4.0 * s, d.cy);
        let blink = (now_ms() / 500.0) as u64 % 2 == 0;
        let dot = if going { rgba(0xFF3B30, if paused { 0.4 } else if blink { 1.0 } else { 0.35 }) } else { d.off };
        d.p.fill(rect(r.left + 4.0 * s, cy - k, r.left + 4.0 * s + 2.0 * k, cy + k), k, dot);
        d.p.text(&time(seconds), rect(r.left + 18.0 * s, r.top, r.right + 4.0 * s, r.bottom), 13.5, if going { th.text } else { th.text2 }, SEMI_BOLD, LEFT);
        d.p.fill(rect(d.x, cy - 14.0 * s, d.x + s, cy + 14.0 * s), 0.0, th.stroke);
        d.x += s + gap;
        for ((id, on, label), w) in checks.into_iter().zip(wc) { d.check(id, w, on, idle, label); }
        if idle {
            let k = 16.0 * s;
            let r = d.place(2.0 * k);
            let r = rect(r.left, cy - k, r.right, cy + k);
            d.r[CLOSE] = r;
            if hot == CLOSE { d.p.fill(r, k, d.hot_bg); }
            d.p.feather_icon("x", r, 15.0 * s, th.text2);
        }
        let hits = d.r;
        drop(d);
        Ok((cv.finish()?, hits))
    };
    match draw() {
        Ok((d, hits)) => {
            with(|b| b.r = hits);
            let wr = win::window_rect(h);
            let old = wr.right - wr.left;
            let x = if old <= 10 { wr.left - w as i32 / 2 } else { wr.left + (old - w as i32) / 2 }; // nasce com 1 px no centro; depois cresce e encolhe pelo centro
            win::present(h, &d, x, wr.top, 255);
        }
        Err(e) => vizu_core::diag::log(&format!("barra de gravação: {e}")),
    }
}

/// A caixa do relógio sai (ou volta) da captura junto com a opção "Esconder".
fn hide_clock(on: bool) {
    let was = with(|b| std::mem::replace(&mut b.clock_hidden, on));
    match clock::window() {
        None => with(|b| b.clock_hidden = false),
        Some(h) if was != on => unsafe { let _ = SetWindowDisplayAffinity(h, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }); },
        _ => {}
    }
}
fn redraw() { render(); island::render_all(); }

fn start() {
    let Some((h, state, excluded, sound, mic, hide)) = with(|b| b.wnd.map(|h| (h, b.state(), b.excluded, b.sound, b.mic, b.hide))) else { return };
    match state {
        State::Recording { paused: true, .. } => { with(|b| if let Some(r) = &b.rec { r.pause(false); }); return redraw(); }
        State::Idle => {}
        _ => return,
    }
    let ask = t("Este Windows não deixa esconder a barra da gravação: ela vai aparecer no vídeo. Gravar assim mesmo?", "This Windows can't hide the recording bar: it will appear in the video. Record anyway?",
        "Este Windows no permite ocultar la barra de grabación: aparecerá en el video. ¿Grabar de todos modos?");
    if !excluded && unsafe { MessageBoxW(Some(h), &hs(ask), w!("Vizu"), MB_YESNO | MB_ICONQUESTION) } != IDYES { return; }
    if state_now_busy() { return; } // o atalho pode ter gravado enquanto a pergunta estava aberta
    if hide { hide_clock(true); }
    island::show_in_capture(false); // antes do primeiro quadro
    let monitor = Target::new(HWND(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }.0));
    match Recorder::start(Options { monitor, computer_sound: sound, microphone: mic, hide, notify: Target::new(h), msg: DONE }) {
        Ok(r) => { with(|b| (b.rec, b.saving) = (Some(r), false)); win::timer(h, 1, 250); redraw(); }
        Err(e) => {
            hide_clock(false);
            island::show_in_capture(true);
            toast::set_action(Action::Nothing);
            toast::show(t("Não foi possível gravar", "Couldn't record", "No se pudo grabar"), &e, 7000, toast::State::Error);
        }
    }
}
fn state_now_busy() -> bool { state() != State::Idle }
fn stop() {
    if !matches!(state(), State::Recording { .. }) { return; }
    with(|b| { b.saving = true; if let Some(r) = &b.rec { r.stop(); } }); // o motor fecha o arquivo e avisa com DONE
    redraw();
}
fn finished(h: HWND, f: Finished) {
    win::kill_timer(h, 1);
    hide_clock(false);
    island::show_in_capture(true);
    drop(with(|b| { b.saving = false; b.rec.take() }));
    if f.saved {
        let name = name_of(&f.path);
        let text = if !f.error.is_empty() { format!("{} · {name}", f.error) } else if !f.warning.is_empty() { format!("{}· {name}", f.warning) } else { name };
        toast::set_action(Action::Reveal(vec![f.path]));
        toast::show(t("Gravação salva · clique para ver na pasta", "Recording saved · click to show in folder", "Grabación guardada · clic para ver en la carpeta"), &text, 8000, toast::State::Done);
    } else {
        toast::set_action(Action::Nothing);
        toast::show(t("A gravação não foi salva", "The recording wasn't saved", "La grabación no se guardó"), &f.error, 8000, toast::State::Error);
    }
    island::render_all();
    unsafe { let _ = DestroyWindow(h); }
}

impl Window for Bar {
    const CLASS: PCWSTR = w!("DesignThumbsRecord");
    fn message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let hit = || { let p = win::point(lp); with(|b| (1..b.r.len()).find(|&i| ui::hit(&b.r[i], p)).unwrap_or(0)) };
        let hot = |id: usize| if with(|b| std::mem::replace(&mut b.hot, id)) != id { render(); };
        match msg {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_TIMER => { let _ = wp; render(); }
            WM_MOUSEMOVE => {
                hot(hit());
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
            }
            WM_MOUSELEAVE => hot(0),
            WM_SETCURSOR => { win::set_cursor(if with(|b| b.hot) != 0 { IDC_HAND } else { IDC_SIZEALL }); return Some(LRESULT(1)); }
            WM_LBUTTONDOWN => {
                let flip = |key: &str, get: fn(&mut Bar) -> &mut bool| { let on = with(|b| { let v = get(b); *v = !*v; *v }); reg::write_bool(key, on); render(); };
                match hit() {
                    GO => start(),
                    PAUSE => { with(|b| if let Some(r) = &b.rec { r.pause(true); }); redraw(); }
                    STOP => stop(),
                    SOUND => flip("RecSystemAudio", |b| &mut b.sound),
                    MIC => flip("RecMic", |b| &mut b.mic),
                    HIDE => flip("RecHide", |b| &mut b.hide),
                    CLOSE => if state() == State::Idle { unsafe { let _ = DestroyWindow(h); } },
                    _ => unsafe { let _ = ReleaseCapture(); SendMessageW(h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0))); }, // arrastar (até para outro monitor)
                }
            }
            DONE => if let Some(f) = unsafe { take_box::<Finished>(lp) } { finished(h, *f); },
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => { render(); return None; }
            WM_DESTROY => with(|b| if b.wnd == Some(h) { b.wnd = None; }),
            _ => return None,
        }
        win::HANDLED
    }
}

/// Abre a barra no topo, no meio do monitor do relógio (ou do mouse).
pub fn open_bar() -> Res<()> {
    if with(|b| b.wnd).is_some() { render(); return Ok(()); }
    let m = unsafe { match clock::window().filter(|&c| win::visible(c)) { Some(c) => MonitorFromWindow(c, MONITOR_DEFAULTTOPRIMARY), None => MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTOPRIMARY) } };
    let area = win::monitor_info(m).rcWork;
    let at = Place::new((area.left + area.right) / 2, area.top + 4 + island::room(m), 1, 1); // embaixo da ilha, sem cobrir
    let h = win::create::<Bar>(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE, "Vizu", WS_POPUP, at, None)?;
    let excluded = unsafe { SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) }.is_ok();
    with(|b| *b = Bar { wnd: Some(h), excluded, sound: reg::read_bool("RecSystemAudio", true), mic: reg::read_bool("RecMic", false), hide: reg::read_bool("RecHide", false), ..Default::default() });
    render();
    unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
    Ok(())
}
/// Abre a barra, grava ou para (RecordShortcut).
pub fn shortcut() -> Res<()> {
    if with(|b| b.wnd).is_none() { return open_bar(); }
    match state() { State::Idle => start(), State::Recording { .. } => stop(), State::Saving => {} }
    Ok(())
}
/// Encerrando o Vizu: termina o arquivo que estiver gravando.
pub fn shutdown() {
    let Some(r) = with(|b| b.rec.take()) else { return };
    drop(r); // para, espera o arquivo fechar e não avisa mais ninguém
    hide_clock(false);
}

#[cfg(test)]
mod tests {
    #[test]
    fn tempo() { assert_eq!([super::time(0), super::time(3725), super::time(36000)], ["00:00:00", "01:02:05", "10:00:00"]); }
}
