//! Fonte: Widgets.inc.h (VizuWidget: disco, desempenho, bateria, música). Dono: B.
//! Janelas em camadas como o relógio: arrastam para qualquer lugar, abrem ao passar o mouse, nunca roubam o foco.
//! Medição e Otimizar em widgets/perf.rs, desenho em widgets/draw.rs, música em music_ui.rs.
pub mod draw;
pub mod kit;
pub mod perf;
use crate::{ai_battery, ai_notch, app, clean_ui, clock, island, music_ui, win::{self, Window, HANDLED}};
use kit::{destroy, item, layered, message_box, on_monitor, popup, track_leave, work_area};
use std::cell::{Cell, RefCell};
use vizu_core::{config::lite, dib::Dib, i18n::t, reg::*, ui::{hit, Rect}, win::Target};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::Gdi::*, UI::{Accessibility::*, Controls::WM_MOUSELEAVE, HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Disk, Perf, Ai, Bat, Music }
impl Kind {
    pub const ALL: [Self; 5] = [Self::Disk, Self::Perf, Self::Ai, Self::Bat, Self::Music];
    /// Chave liga/desliga, também prefixo da posição (X e Y).
    pub fn key(self) -> &'static str { match self { Self::Disk => "DiskWidget", Self::Perf => "PerfWidget", Self::Ai => "AiWidget", Self::Bat => "BatWidget", Self::Music => "MusicWidget" } }
    /// Chaves de anexado à barra de tarefas e da posição nela, e a distância padrão da direita (perto da bandeja, sem cobrir o relógio do Windows).
    fn dock(self) -> Option<(&'static str, &'static str, i32)> {
        match self { Self::Perf => Some(("PerfDocked", "PerfDockX", 360)), Self::Bat => Some(("BatDocked", "BatDockX", 560)), Self::Music => Some(("MusicDocked", "MusicDockX", 700)), _ => None }
    }
}
/// O que está sob o mouse (`hot`). Na música: 1 + o índice em `Layout::items`.
pub const BTN: usize = 1;
/// "Fechar" do maior culpado.
pub const CLOSE: usize = 2;
pub const OPT: usize = 3;
pub const APPLY: usize = 4;
pub const BACK: usize = 5;
pub const ITEM: usize = 10;
/// Regiões clicáveis, em coordenadas da janela.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout { pub btn: Rect, pub close: Rect, pub opt: Rect, pub apply: Rect, pub back: Rect, pub items: Vec<Rect> }
impl Layout {
    fn at(&self, p: POINT) -> usize {
        if let Some(i) = self.items.iter().rposition(|r| hit(r, p)) { return ITEM + i; }
        [(BTN, self.btn), (CLOSE, self.close), (OPT, self.opt), (APPLY, self.apply), (BACK, self.back)].into_iter().find(|(_, r)| hit(r, p)).map_or(0, |(k, _)| k)
    }
}
/// O que o desenho precisa saber do estado. `lit`: realçado (mouse em cima, ou aberto).
#[derive(Debug, Clone, Copy)]
pub struct View { pub open: bool, pub hot: usize, pub lit: bool }
struct Widget {
    h: HWND, open: bool, pressed: bool, down: POINT, hot: usize, docked: bool, lay: Layout,
    /// Desempenho: a lista do Otimizar, quando aberta.
    tips: Option<Vec<perf::Tip>>,
    /// Canto de cima, à esquerda, do cartão fechado.
    at: POINT,
}
thread_local! {
    static WD: RefCell<[Option<Widget>; 5]> = const { RefCell::new([const { None }; 5]) };
    static HOOKS: Cell<[HWINEVENTHOOK; 3]> = Cell::default();
}
fn with<T>(k: Kind, f: impl FnOnce(&mut Widget) -> T) -> Option<T> { WD.with_borrow_mut(|w| w[k as usize].as_mut().map(f)) }
/// A janela do widget, se ele está na tela (o de IA tem janela própria: ai_notch).
pub fn window(k: Kind) -> Option<HWND> { with(k, |w| w.h) }
fn kind_of(h: HWND) -> Option<Kind> { Kind::ALL.into_iter().find(|k| window(*k) == Some(h)) }
pub fn on(k: Kind) -> bool { !lite() && read_bool(k.key(), false) }
fn top(h: HWND) { unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }

/// Mostra o cartão solto: cresce para baixo e, se não couber, para cima (o cartão fechado fica no lugar).
/// Aberto a partir da barra de tarefas (`tb`): logo acima dela, ou abaixo se ela estiver em cima.
pub fn place(h: HWND, d: &Dib, at: POINT, tb: Option<RECT>) {
    let (m, size) = ((draw::MARGIN * win::scale(h)) as i32, d.size());
    let near = tb.map_or(at, |r| POINT { x: r.left, y: r.top });
    let mi = win::monitor_info(unsafe { MonitorFromPoint(near, MONITOR_DEFAULTTONEAREST) });
    let (mut x, mut y) = (at.x - m, at.y - m);
    if let Some(r) = tb { y = if r.top > mi.rcMonitor.top { r.top - size.cy + m } else { r.bottom - m }; }
    else if y + size.cy > mi.rcWork.bottom { y = mi.rcWork.top.max(mi.rcWork.bottom - size.cy); }
    if x + size.cx > mi.rcWork.right { x = mi.rcWork.left.max(mi.rcWork.right - size.cx); }
    win::present(h, d, x, y, 255);
}
/// Mostra o desenho anexado, no meio da altura da barra.
pub fn place_docked(h: HWND, d: &Dib, x: i32, tb: &RECT) {
    let size = d.size();
    win::present(h, d, x.min(tb.right - size.cx - 4).max(tb.left + 4), tb.top + (tb.bottom - tb.top - size.cy) / 2, 255);
}
fn render(k: Kind) {
    if k == Kind::Ai { return ai_notch::render(); }
    let Some((h, v, docked, at, tips)) = with(k, |w| (w.h, View { open: w.open, hot: w.hot, lit: w.hot > 0 || w.open }, w.docked, w.at, w.tips.clone())) else { return };
    if k == Kind::Music {
        if let Some(items) = music_ui::render(h, docked, v.hot, at) { with(k, |w| w.lay = Layout { items, ..Default::default() }); }
        return;
    }
    let (tb, s) = (if docked { win::taskbar_rect() } else { None }, win::scale(h));
    if let Some(tb) = tb.filter(|_| !v.open) {
        let d = if k == Kind::Bat { draw::bat_docked(&v, &ai_battery::devices(), &tb) } else { draw::perf_docked(&v, &perf::get(), &tb) };
        if let Ok(d) = d { with(k, |w| w.lay = Layout::default()); place_docked(h, &d, at.x, &tb); }
        return;
    }
    let made = match k { Kind::Disk => draw::disk(&v, s), Kind::Bat => draw::bat(&v, &ai_battery::devices(), s), _ => draw::perf(&v, &perf::get(), tips.as_deref(), s) };
    let Ok((d, lay)) = made else { return };
    with(k, |w| w.lay = lay);
    place(h, &d, at, tb);
}
pub fn render_all() {
    for k in Kind::ALL { render(k); }
    island::render_all();
}

/// Botão direito: anexar/desanexar e ocultar.
fn menu(k: Kind, h: HWND, docked: bool) {
    const DOCK: usize = 1;
    const HIDE: usize = 2;
    let mut v = vec![];
    if k.dock().is_some() { v.push(item(DOCK, if docked { t("Desanexar da barra de tarefas", "Detach from the taskbar", "Desanclar de la barra de tareas") } else { t("Anexar à barra de tarefas", "Attach to the taskbar", "Anclar a la barra de tareas") })); }
    v.push(item(HIDE, t("Ocultar widget", "Hide widget", "Ocultar widget")));
    match popup(h, &v) {
        DOCK => dock(k, !docked),
        HIDE => { write_dword(k.key(), 0); unsafe { let _ = PostMessageW(Some(h), WM_APP + 70, WPARAM(0), LPARAM(0)); } } // fecha fora do laço do menu
        _ => {}
    }
}
/// Jogo, vídeo ou captura de tela cobrindo o monitor. A área de trabalho e a barra também cobrem, mas não são tela cheia.
fn fullscreen(me: HWND) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() || fg == me || matches!(win::class_of(fg).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") { return false; }
    let (r, m) = (win::window_rect(fg), win::monitor_info(unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) }).rcMonitor);
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

const TICK: usize = 1;
/// Música: logo depois de um comando.
const SOON: usize = 2;
/// Música anexada: animação das barrinhas.
pub const WAVE: usize = 3;
/// Fecha o cartão um pouco depois de o mouse sair.
const LEAVE: usize = 4;
struct Win;
impl Window for Win {
    const CLASS: PCWSTR = w!("VizuWidget");
    fn message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let k = kind_of(h)?;
        let p = win::point(lp);
        match msg {
            WM_TIMER => {
                match wp.0 {
                    TICK => tick(k, h),
                    SOON => { win::kill_timer(h, SOON); render(k); }
                    WAVE => render(k),
                    LEAVE => { win::kill_timer(h, LEAVE); with(k, |w| { w.open = false; w.hot = 0; w.tips = None; }); render(k); }
                    _ => {}
                }
                HANDLED
            }
            WM_MOUSEMOVE => { moved(k, h, p); HANDLED }
            WM_MOUSELEAVE => {
                let (redraw, wait) = with(k, |w| { let hot = std::mem::take(&mut w.hot); ((k == Kind::Bat && w.docked) || (k == Kind::Music && hot > 0), w.open.then_some(if w.tips.is_some() { 2500 } else { 400 })) })?;
                if redraw { render(k); }
                if let Some(ms) = wait { win::timer(h, LEAVE, ms); } // fecha com um respiro (mais longo no Otimizar)
                HANDLED
            }
            WM_SETCURSOR => { win::set_cursor(if with(k, |w| w.hot > 0)? { IDC_HAND } else { IDC_ARROW }); Some(LRESULT(1)) }
            WM_LBUTTONDOWN => { with(k, |w| { w.pressed = true; w.down = p; }); unsafe { SetCapture(h); } HANDLED }
            WM_LBUTTONUP => {
                let was = with(k, |w| std::mem::take(&mut w.pressed))?;
                unsafe { let _ = ReleaseCapture(); }
                if was { clicked(k, h, p); }
                HANDLED
            }
            WM_MOVING => { // anexado: só anda na horizontal, dentro da barra
                let tb = with(k, |w| w.docked)?.then(win::taskbar_rect).flatten()?;
                let r = unsafe { &mut *(lp.0 as *mut RECT) };
                let (w, ht) = (r.right - r.left, r.bottom - r.top);
                r.top = tb.top + (tb.bottom - tb.top - ht) / 2;
                r.left = r.left.min(tb.right - 4 - w).max(tb.left + 4);
                (r.right, r.bottom) = (r.left + w, r.top + ht);
                Some(LRESULT(1))
            }
            WM_RBUTTONUP => {
                let docked = with(k, |w| { w.open = false; w.tips = None; w.docked })?;
                render(k);
                menu(k, h, docked);
                HANDLED
            }
            m if m == WM_APP + 70 => { enable(k, false); HANDLED }
            ai_battery::FRESH => { render(k); HANDLED }
            WM_EXITSIZEMOVE => {
                let (r, m) = (win::window_rect(h), (draw::MARGIN * win::scale(h)) as i32);
                if with(k, |w| w.docked)? {
                    with(k, |w| w.at.x = r.left);
                    if let Some((_, key, _)) = k.dock() { write_dword(key, r.left as u32); }
                } else {
                    let at = POINT { x: r.left + m, y: r.top + m };
                    with(k, |w| w.at = at);
                    write_dword(&format!("{}X", k.key()), at.x as u32);
                    write_dword(&format!("{}Y", k.key()), at.y as u32);
                }
                HANDLED
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => { render(k); None }
            _ => None,
        }
    }
}
/// Desempenho e música: 1 s. Disco e bateria mudam devagar: 1 min.
fn tick(k: Kind, h: HWND) {
    let Some((open, docked, list)) = with(k, |w| (w.open, w.docked, w.tips.is_some())) else { return };
    if k == Kind::Perf { perf::sample(list, open); }
    if k == Kind::Bat { ai_battery::refresh_batteries(Target::new(h)); }
    if docked && !open { top(h); }
    if !fullscreen(h) { render(k); } // o relógio de 1 s continua: desligado aqui, nada o religaria e o widget pararia de vez
}
fn moved(k: Kind, h: HWND, p: POINT) {
    enum Do { Drag, Draw(bool), Nothing }
    let what = with(k, |w| {
        if w.pressed && ((p.x - w.down.x).abs() > 4 || (p.y - w.down.y).abs() > 4) { (w.open, w.pressed) = (false, false); return Do::Drag; }
        if k == Kind::Music || (k == Kind::Bat && w.docked) { // anexada: só realça; não abre o cartão em cima da barra de tarefas
            let hot = if k == Kind::Bat { BTN } else { music_ui::hot_at(&w.lay.items, p) };
            return if std::mem::replace(&mut w.hot, hot) != hot { Do::Draw(false) } else { Do::Nothing };
        }
        let hot = w.lay.at(p);
        let (opened, changed) = (!std::mem::replace(&mut w.open, true), std::mem::replace(&mut w.hot, hot) != hot);
        if opened || changed { Do::Draw(opened) } else { Do::Nothing }
    }).unwrap_or(Do::Nothing);
    win::kill_timer(h, LEAVE);
    match what {
        Do::Drag => {
            render(k);
            unsafe { let _ = ReleaseCapture(); SendMessageW(h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0))); }
            return;
        }
        Do::Draw(opened) => {
            if opened { if k == Kind::Perf { perf::processes(); } top(h); } // aberto fica por cima do outro widget
            render(k);
        }
        Do::Nothing => {}
    }
    track_leave(h);
}
fn clicked(k: Kind, h: HWND, p: POINT) {
    let Some((hot, docked, open)) = with(k, |w| (w.lay.at(p), w.docked, w.open)) else { return };
    match k {
        Kind::Music => {
            let items = with(k, |w| w.lay.items.clone()).unwrap_or_default();
            if music_ui::click(&items, p) { render(k); }
            win::timer(h, SOON, 400); // redesenha logo que o player responder
        }
        Kind::Bat => if docked || hot == BTN { ai_battery::refresh_batteries(Target::new(h)); },
        _ => match hot {
            ITEM.. => { with(k, |w| if let Some(o) = w.tips.as_mut().and_then(|t| t.get_mut(hot - ITEM)) { o.on = !o.on; }); render(k); }
            OPT => { let tips = perf::tips(); with(k, |w| w.tips = Some(tips)); render(k); }
            BACK => { with(k, |w| w.tips = None); render(k); }
            APPLY => {
                let tips = with(k, |w| { w.open = false; w.tips.take() }).flatten().unwrap_or_default();
                render(k);
                perf::apply(h, tips);
            }
            CLOSE => if let Some(u) = perf::get().top.first() { perf::close(u.exe.clone()); },
            BTN => app::show(clean_ui::open()),
            _ => if k == Kind::Disk && !open { app::show(clean_ui::open()); },
        },
    }
}

// Widgets anexados voltam para cima da barra de tarefas na hora em que o Windows a traz para a frente (Win+D, Alt+Tab,
// captura de tela), como o relógio anexado. Sem isso sumiam até o próximo segundo, ou de vez.
unsafe extern "system" fn z_event(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let _ = std::panic::catch_unwind(|| for k in Kind::ALL {
        if let Some(h) = with(k, |w| (w.docked && !w.open).then_some(w.h)).flatten().filter(|h| win::visible(*h) && clock::covered(*h)) { top(h); }
    });
}
fn hooks() {
    let any = WD.with_borrow(|v| v.iter().flatten().any(|w| w.docked));
    if any != HOOKS.get()[0].is_invalid() { return; }
    for k in HOOKS.take() { if !k.is_invalid() { unsafe { let _ = UnhookWinEvent(k); } } }
    if any { HOOKS.set(clock::order_hooks(z_event)); }
}

/// Canto de cima, à direita: disco, desempenho logo abaixo e a bateria embaixo dos outros.
fn default_at(k: Kind) -> POINT {
    let (s, wa) = (unsafe { GetDpiForSystem() } as f32 / 96.0, work_area());
    let n = if read_bool("DiskAll", false) { vizu_core::disks::all().len().max(1) } else { 1 };
    let mut below = if on(Kind::Disk) { 20.0 + 56.0 + (n - 1) as f32 * 30.0 + 16.0 } else { 20.0 };
    if matches!(k, Kind::Bat | Kind::Music) && on(Kind::Perf) { below += 76.0; }
    POINT { x: wa.right - (240.0 * s) as i32, y: wa.top + (if k == Kind::Disk { 20.0 } else { below } * s) as i32 }
}
/// Cria ou fecha a janela; quem chama grava a chave antes.
pub fn enable(k: Kind, on: bool) {
    if k == Kind::Ai { return ai_notch::enable(on && !lite()); }
    if !on || lite() {
        if let Some(w) = WD.with_borrow_mut(|v| v[k as usize].take()) { destroy(w.h); }
        if k == Kind::Music { music_ui::sync(); }
        return hooks();
    }
    if window(k).is_some() { return render(k); }
    let h = match layered::<Win>(WS_EX_TOPMOST, "Vizu") { Ok(h) => h, Err(e) => return app::show(Err(e)) };
    let read = |suffix| read_dword(&format!("{}{suffix}", k.key()), 0x8000_0000);
    let saved = POINT { x: read("X") as i32, y: read("Y") as i32 };
    let mut at = if saved.x as u32 == 0x8000_0000 || !on_monitor(saved.x, saved.y) { default_at(k) } else { saved };
    let tb = k.dock().filter(|(key, ..)| read_bool(key, false)).and_then(|d| Some((d, win::taskbar_rect()?)));
    if let Some(((_, key, off), tb)) = tb {
        at.x = match read_dword(key, 0x8000_0000) { 0x8000_0000 => tb.right - off * unsafe { GetDpiForSystem() } as i32 / 96, x => x as i32 };
    }
    let w = Widget { h, open: false, pressed: false, down: POINT::default(), hot: 0, docked: tb.is_some(), lay: Layout::default(), tips: None, at };
    WD.with_borrow_mut(|v| v[k as usize] = Some(w));
    match k { Kind::Perf => perf::sample(false, false), Kind::Bat => ai_battery::refresh_batteries(Target::new(h)), Kind::Music => music_ui::sync(), _ => {} } // música: a primeira leitura chega em até 1 s
    render(k);
    unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
    win::timer(h, TICK, if matches!(k, Kind::Perf | Kind::Music) { 1000 } else { 60_000 });
    hooks();
}
pub fn dock(k: Kind, on: bool) {
    let Some((key, ..)) = k.dock() else { return };
    if on && win::taskbar_rect().is_none() {
        message_box(window(k), t("A barra de tarefas precisa estar na horizontal (embaixo ou em cima).", "The taskbar must be horizontal (bottom or top).", "La barra de tareas debe estar en horizontal."), MB_OK | MB_ICONINFORMATION);
        return;
    }
    write_dword(key, on as u32);
    enable(k, false); // recria na posição certa
    enable(k, true);
}
/// Na abertura: tudo o que está ligado, e a ilha.
pub fn start() { for k in Kind::ALL { enable(k, on(k)); } island::sync(); }
