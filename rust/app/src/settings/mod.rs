// settings - Configurações (VizuSettings) e o fundo escuro atrás delas (VizuDim).
// mod.rs: janela, foco e teclado. view.rs: desenho e peças. pages.rs: páginas. actions.rs: o que cada controle faz. texts.rs, ids.rs: textos e números.
mod actions;
mod ask_text;
#[allow(dead_code)] // faixas de botões: os do meio são usados por conta (AI_EDGE0 + i)
mod ids;
mod pages;
mod texts;
mod view;

use crate::{app, global_keys::{self, Clash, KEYS}, win::{self, Window, HANDLED}};
pub use actions::{ring_app, RING_APPS};
use ids::*;
use std::cell::{Cell, RefCell};
use texts::*;
use vizu_core::{error::Res, i18n::t, reg::{read_dword, write_dword}, ui::{anim_ms, enable_glass, hit, Anim, Rect, Surface, ANIM_TICK}, win::now_ms};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::Gdi::*, UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

// Páginas do menu lateral.
const PG_GERAL: i32 = 0;
const PG_VER: i32 = 1;
const PG_CONV: i32 = 2;
const PG_RELOGIO: i32 = 3;
const PG_WIDGETS: i32 = 4;
const PG_ISLE: i32 = 5;
const PG_FERR: i32 = 6;
const PG_WALL: i32 = 7;
const PG_TECLADO: i32 = 8;
const PG_COUNT: i32 = 9;
// Grupos com "Avançado": cada um usa o botão ADV0 + número, até ADV5.
const SEC_CONV: usize = 0;
const SEC_TIME: usize = 1;
const SEC_CLEAN: usize = 2;
const SEC_OTHER: usize = 3;
const SEC_SYS: usize = 4;
const SEC_AI: usize = 5;

const BROWSER_BACK: u32 = 1; // APPCOMMAND_BROWSER_BACKWARD e FORWARD
const BROWSER_FORWARD: u32 = 2;
const OPEN_KEY: i32 = 0x40000; // animação de abrir e fechar
const MIN_W: f32 = 820.0; // menor tamanho da janela, em px a 100%
const MIN_H: f32 = 560.0;
const NEON_PRESETS: [u32; 6] = [0xFF6633, 0xFF2D95, 0x00E5FF, 0xB6FF3B, 0xA855F7, 0xFFD400];
const RAIN_COLORS: [u32; 5] = [0x0E1014, 0xFF6633, 0x00FF88, 0x00AAFF, 0xFF0066];
const NOWHERE: POINT = POINT { x: -100_000, y: -100_000 };

/// Controle na ordem do Tab, inclusive os que rolaram para fora. `grp`: opções de um mesmo seletor (uma parada só); `sel`: a escolhida.
#[derive(Clone, Copy)]
struct Foc { id: i32, r: Rect, scroll: bool, grp: i32, sel: bool }
#[derive(Clone, Copy)]
struct Visit { nav: i32, page: i32, scroll: f32 }
/// Dica visível (esmaece ao sair).
#[derive(Default)]
struct Tip { text: String, at: Rect, side: bool }
/// Lente da seleção do menu (mola).
struct Lens { from: f32, to: f32, t0: f64 }
#[derive(Clone, PartialEq)]
enum Ask { Uninstall, Reset, /** Avisos do Claude Code: o trecho que entra no settings.json. */ Claude(String) }

struct State {
    hits: Vec<(i32, Rect)>, focs: Vec<Foc>, tips: i32, tip: Tip,
    mouse: POINT, down: bool, hot: i32,
    /// Controle com o foco do teclado e controle em que o botão do mouse desceu (0 = nenhum).
    focus: i32, press: i32,
    /// Deslizante sendo arrastado e o valor ainda não gravado.
    drag: Option<(i32, i32)>,
    /// `page`: 0 = a página do menu, 1 = Sobre o programa, 2 = Agradecimentos, 3 = Termos.
    nav: i32, page: i32, scroll: f32, content_h: f32, page_t0: f64, lens: Lens,
    /// Páginas visitadas (voltar e avançar).
    hist: Vec<Visit>, hist_at: usize,
    nav_mini: bool, adv: [bool; 6],
    /// Página Widgets: qual está no painel de ajustes (posição em Kind::ALL; None = o primeiro ligado).
    w_sel: Option<usize>,
    /// Busca: texto, se o campo recebe as teclas, e a página e o widget de cada resultado.
    query: String, searching: bool, found: Vec<(i32, Option<usize>)>,
    saved: String, saved_t: f64,
    ask: Option<Ask>, ask_from: i32,
    /// Capturando atalho: id da ação (0 = não). `refused`: ação, combinação recusada e quem já a usa.
    cap: i32, refused: Option<(usize, u32, Clash)>,
    closing: bool,
    /// Idiomas do OCR, lidos uma vez.
    langs: Option<String>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            hits: vec![], focs: vec![], tips: 0, tip: Tip::default(), mouse: NOWHERE, down: false, hot: 0, focus: 0, press: 0, drag: None,
            nav: 0, page: 0, scroll: 0.0, content_h: 0.0, page_t0: -1e9, lens: Lens { from: 0.0, to: 0.0, t0: -1e9 }, hist: vec![], hist_at: 0,
            nav_mini: false, adv: [false; 6], w_sel: None, query: String::new(), searching: false, found: vec![], saved: String::new(), saved_t: -1e9,
            ask: None, ask_from: 0, cap: 0, refused: None, closing: false, langs: None,
        }
    }
}
impl State {
    fn can_step(&self, d: i32) -> bool { if d < 0 { self.hist_at > 0 || !self.query.is_empty() } else { self.hist_at + 1 < self.hist.len() && self.query.is_empty() } }
    /// O último desenhado fica por cima.
    fn hit_at(&self, p: POINT) -> i32 { self.hits.iter().rev().find(|x| hit(&x.1, p)).map_or(0, |x| x.0) }
}
#[derive(Default)]
struct Ui { st: State, an: Anim, surf: Surface }
thread_local! {
    static UI: RefCell<Ui> = RefCell::default();
    static WND: Cell<Option<HWND>> = const { Cell::new(None) };
    static DIM: Cell<Option<HWND>> = const { Cell::new(None) };
}
/// Só para ler ou mudar o estado: nada aqui dentro pode chamar o Windows.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> R { UI.with_borrow_mut(|u| f(&mut u.st)) }

/// A janela, se estiver aberta (o tema aplica o vidro nela).
pub fn window() -> Option<HWND> { WND.get() }
/// Selo "Salvo" no canto das Configurações.
pub fn saved(text: &str) { with(|s| (s.saved, s.saved_t) = (text.into(), now_ms())); }

// ---------- foco do teclado ----------
fn focus_on(h: HWND, f: Foc) { // põe o foco no controle e rola até ele aparecer
    let (s, bottom) = (win::scale(h), client(h).bottom as f32);
    with(|st| {
        (st.focus, st.searching) = (f.id, f.id == SEARCH_BOX);
        if !f.scroll { return; }
        if f.r.top < 76.0 * s { st.scroll -= 76.0 * s - f.r.top; } else if f.r.bottom > bottom - 24.0 * s { st.scroll += f.r.bottom - bottom + 24.0 * s; }
        if st.focs.iter().find(|e| e.scroll).is_some_and(|e| e.id == f.id) { st.scroll = 0.0; } // o primeiro da página traz o título junto
        st.scroll = st.scroll.min((st.content_h - bottom).max(0.0)).max(0.0);
    });
    win::invalidate(h);
}
/// Próximo controle do Tab; um seletor inteiro é uma parada só, na opção escolhida.
fn next_tab(f: &[Foc], from: i32, back: bool) -> Option<Foc> {
    let n = f.len();
    if n == 0 { return None; }
    let mut at = f.iter().rposition(|e| e.id == from);
    let grp = at.map_or(0, |i| f[i].grp);
    for _ in 0..n {
        let i = match at { None => if back { n - 1 } else { 0 }, Some(i) => (i + if back { n - 1 } else { 1 }) % n };
        at = Some(i);
        if grp == 0 || f[i].grp != grp { break; }
    }
    let i = at?;
    let same = || f.iter().filter(|e| f[i].grp != 0 && e.grp == f[i].grp);
    same().rfind(|e| e.sel).or_else(|| same().next()).or(Some(&f[i])).copied()
}
fn is_nav(id: i32) -> bool { (NAV0..=NAV_LAST).contains(&id) }
/// Setas: o vizinho mais perto naquela direção. `nav`: página aberta.
fn next_arrow(f: &[Foc], focus: i32, key: VIRTUAL_KEY, s: f32, nav: i32) -> Option<Foc> {
    let c = *f.iter().rfind(|e| e.id == focus)?;
    let side = key == VK_LEFT || key == VK_RIGHT;
    let dir = if key == VK_LEFT || key == VK_UP { -1.0 } else { 1.0 };
    if is_nav(c.id) && key == VK_RIGHT { return f.iter().find(|e| e.scroll).copied(); } // do menu para a página
    let (cx, cy) = ((c.r.left + c.r.right) / 2.0, (c.r.top + c.r.bottom) / 2.0);
    let (mut low, mut best) = (1e9, None);
    for e in f.iter().filter(|e| e.scroll == c.scroll && e.id != c.id && is_nav(e.id) == is_nav(c.id)) {
        let (dx, dy) = ((e.r.left + e.r.right) / 2.0 - cx, (e.r.top + e.r.bottom) / 2.0 - cy);
        let row = e.r.bottom.min(c.r.bottom) - e.r.top.max(c.r.top) > 0.5 * (e.r.bottom - e.r.top).min(c.r.bottom - c.r.top); // na mesma linha
        if row != side || if side { dx } else { dy } * dir <= s { continue; }
        let cost = if side { dx.abs() } else { (dy.abs() / (8.0 * s)).round() * 1e5 + dx.abs() + if e.id >= TIP0 { 5e4 } else { 0.0 } }; // na vertical, o controle vem antes do "i"
        if cost < low { (low, best) = (cost, Some(*e)); }
    }
    match best {
        Some(b) if b.grp != 0 && b.grp != c.grp && !side => f.iter().find(|e| e.grp == b.grp && e.sel).copied().or(best), // entra no seletor pela opção escolhida, como no Tab
        Some(_) => best,
        None if key == VK_LEFT && c.scroll => f.iter().find(|e| e.id == NAV0 + nav).copied(), // da página para o menu
        None => None,
    }
}

// ---------- janela ----------
fn client(h: HWND) -> RECT { let mut r = RECT::default(); unsafe { let _ = GetClientRect(h, &mut r); } r }
fn drag_to(h: HWND, p: POINT) { // o valor acompanha o cursor e só é gravado ao soltar
    let s = win::scale(h);
    let Some((id, old)) = with(|st| st.drag) else { return };
    let (Some(d), Some(r)) = (actions::slider_for(id), with(|st| st.hits.iter().find(|e| e.0 == id).map(|e| e.1))) else { return };
    let k = ((p.x as f32 - r.left - 10.0 * s) / (r.right - r.left - 20.0 * s)).clamp(0.0, 1.0);
    let v = actions::slider_snap(&d, d.lo as f32 + k * (d.hi - d.lo) as f32);
    if v != old { with(|st| st.drag = Some((id, v))); win::invalidate(h); }
}
fn hit_test(h: HWND, lp: LPARAM) -> u32 { // bordas redimensionam; o topo arrasta
    let mut p = win::point(lp);
    unsafe { let _ = ScreenToClient(h, &mut p); }
    let (rc, s) = (client(h), win::scale(h));
    let free = with(|st| st.hit_at(p) == 0 && st.ask.is_none());
    let inside = if (p.y as f32) < 60.0 * s && free { HTCAPTION } else { HTCLIENT };
    if unsafe { IsZoomed(h) }.as_bool() { return inside; } // maximizada: sem bordas
    let (b, c) = ((6.0 * s) as i32, (20.0 * s) as i32);
    if p.x >= rc.right - c && p.y >= rc.bottom - c { return HTBOTTOMRIGHT; }
    let at = |v, end| if v < b { 0 } else if v >= end - b { 2 } else { 1 };
    match (at(p.y, rc.bottom), at(p.x, rc.right)) {
        (0, 0) => HTTOPLEFT, (0, 1) => HTTOP, (0, _) => HTTOPRIGHT, (1, 0) => HTLEFT, (1, 2) => HTRIGHT,
        (2, 0) => HTBOTTOMLEFT, (2, 1) => HTBOTTOM, (2, _) => HTBOTTOMRIGHT, _ => inside,
    }
}
fn paint(h: HWND) {
    if with(|s| s.nav == PG_FERR && s.langs.is_none()) { // fora do empréstimo: o OCR do Windows pode bombear mensagens
        let l = vizu_core::ocr::languages().unwrap_or_default().join(", ");
        with(|s| s.langs = Some(if l.is_empty() { t("nenhum encontrado", "none found", "ninguno").into() } else { l }));
    }
    let th = app::theme();
    let alive = UI.with_borrow_mut(|u| view::paint(h, &mut u.st, &mut u.an, &mut u.surf, &th));
    if !alive { unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(1), LPARAM(0)); } }
}
/// Executa a ação e pede outro desenho, se a janela ainda existir.
fn act(id: i32) { actions::run(id); if let Some(h) = window() { win::invalidate(h); } }
fn key_down(h: HWND, sys: bool, vk: VIRTUAL_KEY, repeat: bool) -> bool {
    let shown = || win::invalidate(h);
    let was = with(|s| s.cap);
    if actions::capture_key(vk) { // a tecla vira o atalho (Alt incluído)
        if was != 0 && with(|s| s.cap == 0 && s.refused.is_none()) && vk != VK_ESCAPE { saved(t("Atalho salvo", "Shortcut saved", "Atajo guardado")); }
        shown();
        return true;
    }
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let (focus, searching, asking, live) = with(|s| (s.focus, s.searching, s.ask.is_some(), s.focus != 0 && s.focs.iter().any(|f| f.id == s.focus))); // live: não sumiu da tela nem ficou desativado
    if sys {
        if (vk == VK_LEFT || vk == VK_RIGHT) && !asking { act(if vk == VK_LEFT { NAV_BACK } else { NAV_FWD }); return true; } // Alt + setas
        return false;
    }
    let (side, vertical) = (vk == VK_LEFT || vk == VK_RIGHT, vk == VK_UP || vk == VK_DOWN);
    match vk {
        VK_TAB => if let Some(f) = with(|s| next_tab(&s.focs, if s.searching { SEARCH_BOX } else { s.focus }, down(VK_SHIFT))) { focus_on(h, f); return true; },
        VK_RETURN if searching => { if with(|s| !s.query.is_empty() && !s.found.is_empty()) { act(SEARCH0); } shown(); return true; }
        VK_RETURN | VK_SPACE if !repeat && focus != 0 && !searching => { if live && actions::slider_for(focus).is_none() { act(focus); } else { shown(); } return true; }
        _ => {}
    }
    if (side || (vertical && !is_nav(focus))) && live && !searching {
        if side { if let Some(d) = actions::slider_for(focus) { act(d.id + (vk == VK_RIGHT) as i32); return true; } }
        if let Some(f) = with(|s| next_arrow(&s.focs, s.focus, vk, win::scale(h), s.nav)) { focus_on(h, f); }
        return true;
    }
    if vk == VK_ESCAPE {
        if asking { with(|s| s.ask(None)); } else if with(|s| { let q = s.searching || !s.query.is_empty(); if q { s.query.clear(); s.searching = false; s.scroll = 0.0; } q }) {} else if with(|s| s.page != 0) { act(BACK); } else { close(); }
        shown();
        return true;
    }
    if asking { return false; }
    if vk == VK_F && down(VK_CONTROL) { with(|s| (s.nav_mini, s.searching, s.focus) = (false, true, 0)); shown(); return true; }
    if vertical && !searching { // sem foco ou no menu: troca de página
        let nav = with(|s| s.nav);
        let n = (nav + if vk == VK_DOWN { 1 } else { -1 }).clamp(0, PG_COUNT - 1);
        if n != nav { act(NAV0 + n); }
        with(|s| if s.focus != 0 { s.focus = NAV0 + n; });
        shown();
        return true;
    }
    false
}
fn destroyed(h: HWND) {
    win::kill_timer(h, ANIM_TICK);
    let cap = with(|s| s.cap);
    if cap != 0 { actions::capture(cap); }
    UI.with_borrow_mut(|u| {
        u.an = Anim::new();
        u.surf.release();
        let s = &mut u.st;
        (s.closing, s.page, s.searching, s.ask, s.hist_at, s.lens.t0) = (false, 0, false, None, 0, -1e9);
        (s.focus, s.press, s.drag, s.down) = (0, 0, None, false);
        s.query.clear(); s.hist.clear(); s.hits.clear(); s.focs.clear(); s.tip.text.clear();
    });
    WND.set(None);
    if let Some(d) = DIM.take() { unsafe { let _ = DestroyWindow(d); } }
}

struct Settings;
impl Window for Settings {
    const CLASS: PCWSTR = w!("VizuSettings");
    const STYLE: WNDCLASS_STYLES = CS_DBLCLKS;
    const ARROW: bool = true;
    const ICON: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let locked = || with(|s| s.ask.is_some() || s.cap != 0 || s.drag.is_some());
        match m {
            WM_NCHITTEST => return Some(LRESULT(hit_test(h, lp) as isize)),
            WM_GETMINMAXINFO => {
                let (s, mm) = (win::scale(h), unsafe { &mut *(lp.0 as *mut MINMAXINFO) });
                let i = win::monitor_info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) });
                let (ww, wh) = (i.rcWork.right - i.rcWork.left, i.rcWork.bottom - i.rcWork.top);
                mm.ptMinTrackSize = POINT { x: ((MIN_W * s) as i32).min(ww - 40), y: ((MIN_H * s) as i32).min(wh - 40) }; // tela pequena ou escala alta: cabe na tela
                mm.ptMaxPosition = POINT { x: i.rcWork.left - i.rcMonitor.left, y: i.rcWork.top - i.rcMonitor.top };
                mm.ptMaxSize = POINT { x: ww, y: wh }; // maximizada, a barra de tarefas continua visível
            }
            WM_NCLBUTTONDBLCLK if wp.0 as u32 == HTCAPTION => act(BTN_MAX), // duplo clique no topo
            WM_NCXBUTTONUP | WM_XBUTTONUP => { if !locked() { act(if win::hi(wp.0 as isize) == XBUTTON1 as u32 { NAV_BACK } else { NAV_FWD }); } return Some(LRESULT(1)); } // botões laterais do mouse
            WM_APPCOMMAND => { // teclas Voltar e Avançar do teclado
                let c = win::hi(lp.0) & !FAPPCOMMAND_MASK;
                if (c != BROWSER_BACK && c != BROWSER_FORWARD) || locked() { return None; }
                act(if c == BROWSER_BACK { NAV_BACK } else { NAV_FWD });
                return Some(LRESULT(1));
            }
            WM_EXITSIZEMOVE => if !unsafe { IsZoomed(h) }.as_bool() { // guarda o tamanho, em px a 100%
                let (rc, s) = (client(h), win::scale(h));
                write_dword("SettingsW", (rc.right as f32 / s).round() as u32); write_dword("SettingsH", (rc.bottom as f32 / s).round() as u32);
            },
            WM_DPICHANGED => { // foi para um monitor com outra escala
                let r = unsafe { *(lp.0 as *const RECT) };
                unsafe { let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); }
                win::invalidate(h);
            }
            WM_MOUSEMOVE => {
                let p = win::point(lp);
                if with(|s| { s.mouse = p; s.drag.is_some() }) { drag_to(h, p); return HANDLED; }
                let changed = with(|s| { let hot = s.hit_at(p); std::mem::replace(&mut s.hot, hot) != hot });
                if changed || app::theme().neon { win::invalidate(h); } // Crispy: a luz segue o cursor
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
            }
            WM_SETCURSOR if win::lo(lp.0) == HTCLIENT => {
                let hot = with(|s| s.hot);
                win::set_cursor(if hot != 0 && hot != PRIMAO && hot < TIP0 { IDC_HAND } else { IDC_ARROW }); // o segredo não muda o cursor
                return Some(LRESULT(1));
            }
            WM_MOUSELEAVE => { with(|s| (s.mouse, s.down, s.hot) = (NOWHERE, false, 0)); win::invalidate(h); }
            WM_TIMER if wp.0 == ANIM_TICK => { win::kill_timer(h, ANIM_TICK); win::invalidate(h); }
            WM_LBUTTONDOWN => {
                let p = win::point(lp);
                let press = with(|s| { (s.down, s.focus) = (true, 0); s.press = s.hit_at(p); s.press });
                if let Some(d) = actions::slider_for(press) {
                    let v = actions::slider_get(d.id);
                    with(|s| s.drag = Some((d.id, v)));
                    unsafe { SetCapture(h); }
                    drag_to(h, p);
                }
                win::invalidate(h);
            }
            WM_CAPTURECHANGED => if with(|s| { let d = s.drag.take().is_some(); if d { s.down = false; } d }) { win::invalidate(h); }, // interrompido: nada muda
            WM_LBUTTONUP => {
                let p = win::point(lp);
                let (id, press, drag) = with(|s| { s.down = false; (s.hit_at(p), std::mem::take(&mut s.press), s.drag.take()) });
                if let Some((d, v)) = drag { unsafe { let _ = ReleaseCapture(); } actions::slider_commit(d, v); with(|s| s.searching = false); }
                else if id != 0 && id == press { act(id); } // desceu e subiu no mesmo controle
                if window().is_some() { win::invalidate(h); }
            }
            WM_MOUSEWHEEL => {
                let (view, d) = (client(h).bottom as f32, win::hi(wp.0 as isize) as i16 as f32);
                if with(|s| { let ok = s.ask.is_none() && s.drag.is_none(); if ok { s.scroll = (s.scroll - d * 0.6).min((s.content_h - view).max(0.0)).max(0.0); } ok }) { win::invalidate(h); }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => if !key_down(h, m == WM_SYSKEYDOWN, VIRTUAL_KEY(wp.0 as u16), lp.0 & 1 << 30 != 0) { return None; },
            WM_SYSCHAR if with(|s| s.cap != 0) => {} // sem bipe com Alt+tecla durante a captura
            WM_CHAR => { // digitação no campo de busca
                let ok = with(|s| {
                    if !s.searching || s.cap != 0 { return false; }
                    if wp.0 == VK_BACK.0 as usize { s.query.pop(); } else if wp.0 >= 32 && s.query.chars().count() < 60 { s.query.extend(char::from_u32(wp.0 as u32)); } else { return false; }
                    (s.scroll, s.page_t0) = (0.0, anim_ms());
                    true
                });
                if !ok { return None; }
                win::invalidate(h);
            }
            WM_ACTIVATE => {
                let cap = with(|s| s.cap);
                if win::lo(wp.0 as isize) == WA_INACTIVE && cap != 0 { actions::capture(cap); win::invalidate(h); }
                return None;
            }
            WM_SIZE => {
                let min = wp.0 as u32 == SIZE_MINIMIZED;
                if let Some(d) = DIM.get() { unsafe { let _ = ShowWindow(d, if min { SW_HIDE } else { SW_SHOWNOACTIVATE }); } } // minimizada: o fundo escuro some junto
                if !min { UI.with_borrow_mut(|u| u.surf.resize(win::lo(lp.0), win::hi(lp.0))); win::invalidate(h); }
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => return win::paint(h, || paint(h)),
            WM_CLOSE => if wp.0 == 1 || !win::visible(h) || unsafe { IsIconic(h) }.as_bool() { unsafe { let _ = DestroyWindow(h); } } else { close(); }, // wp = 1: fim da animação de fechar
            WM_DESTROY => destroyed(h),
            _ => return None,
        }
        HANDLED
    }
}

/// Fundo das Configurações: a tela escurece, destacando a janela.
struct Dim;
impl Window for Dim {
    const CLASS: PCWSTR = w!("VizuDim");
    const ARROW: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, _lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_LBUTTONDOWN => { close(); HANDLED } // clicar fora fecha
            WM_ERASEBKGND => { unsafe { FillRect(HDC(wp.0 as _), &client(h), HBRUSH(GetStockObject(BLACK_BRUSH).0)); } Some(LRESULT(1)) }
            _ => None,
        }
    }
}
fn show_dim(mon: HMONITOR) -> Option<HWND> {
    let r = win::monitor_info(mon).rcWork; // a barra de tarefas continua visível
    let h = win::create::<Dim>(WS_EX_TOOLWINDOW | WS_EX_LAYERED, "", WS_POPUP, win::Place::new(r.left, r.top, r.right - r.left, r.bottom - r.top), None).ok()?;
    // preto a 85%, sem desfoque: o que está atrás continua visível (o "acrylic" ficava preto chapado em vários PCs com janela layered)
    unsafe { let _ = SetLayeredWindowAttributes(h, COLORREF(0), 217, LWA_ALPHA); let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
    Some(h)
}

pub fn open() -> Res<()> {
    if let Some(h) = window() { unsafe { if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); } let _ = SetForegroundWindow(h); } return Ok(()); }
    let mon = unsafe { MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST) };
    let wk = win::monitor_info(mon).rcWork;
    if let Some(d) = DIM.take() { unsafe { let _ = DestroyWindow(d); } }
    let dim = show_dim(mon);
    DIM.set(dim);
    let s = dim.map_or(1.0, win::scale); // escala do monitor em que a janela vai abrir
    let (ww, wh) = (wk.right - wk.left, wk.bottom - wk.top);
    let size = |name, def, min: f32, room: i32| (((read_dword(name, def) as f32).clamp(min, 4000.0) * s) as i32).min(room - 40); // último tamanho usado
    let (w, hh) = (size("SettingsW", 980, MIN_W, ww), size("SettingsH", 700, MIN_H, wh));
    with(|st| (st.page_t0, st.scroll, st.hot, st.closing) = (anim_ms(), 0.0, 0, false));
    let h = win::create::<Settings>(WS_EX_APPWINDOW, t("Vizu — Configurações", "Vizu — Settings", "Vizu — Configuración"), WS_POPUP | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
        win::Place::new(wk.left + (ww - w) / 2, wk.top + (wh - hh) / 2, w, hh), dim) // o fundo escuro é o dono: a janela fica sempre por cima dele
        .inspect_err(|_| if let Some(d) = DIM.take() { unsafe { let _ = DestroyWindow(d); } })?;
    WND.set(Some(h));
    enable_glass(h, app::theme().dark);
    UI.with_borrow_mut(|u| { u.an = Anim::new(); u.an.start(OPEN_KEY, 0.0, 1.0, 220.0, false); }); // entra com fade + escala 0,98 -> 1
    unsafe { let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h); }
    Ok(())
}
/// Direto na página da ilha.
pub fn open_island() -> Res<()> {
    if window().is_some() { actions::go(PG_ISLE, 0); } else { with(|s| (s.nav, s.page) = (PG_ISLE, 0)); }
    open()?;
    if let Some(h) = window() { win::invalidate(h); }
    Ok(())
}
/// Fecha com fade + escala (~150 ms); a janela some de verdade no fim (WM_CLOSE com wp = 1).
pub fn close() {
    let Some(h) = window() else { return };
    if with(|s| s.closing) { return; }
    if !win::visible(h) || unsafe { IsIconic(h) }.as_bool() { unsafe { let _ = DestroyWindow(h); } return; }
    with(|s| s.closing = true);
    win::invalidate(h);
}

#[cfg(test)]
mod tests {
    use super::*;
    use vizu_core::ui::rect;
    fn f(id: i32, x: f32, y: f32, grp: i32, sel: bool) -> Foc { Foc { id, r: rect(x, y, x + 20.0, y + 20.0), scroll: !is_nav(id) && id != SEARCH_BOX, grp, sel } }
    /// Menu com duas páginas, um seletor de três opções (a segunda escolhida) e uma chave embaixo.
    fn page() -> Vec<Foc> { vec![f(SEARCH_BOX, 0.0, 0.0, 0, false), f(NAV0, 0.0, 40.0, NAV0, true), f(NAV0 + 1, 0.0, 80.0, NAV0, false), f(AGE1, 100.0, 40.0, AGE1, false), f(AGE7, 130.0, 40.0, AGE1, true), f(AGE30, 160.0, 40.0, AGE1, false), f(TOG_AUTO, 160.0, 90.0, 0, false)] }
    #[test]
    fn tab_para_uma_vez_em_cada_seletor() {
        let p = page();
        let go = |from, back| next_tab(&p, from, back).unwrap().id;
        assert_eq!([go(0, false), go(SEARCH_BOX, false), go(NAV0, false), go(AGE7, false), go(TOG_AUTO, false)], [SEARCH_BOX, NAV0, AGE7, TOG_AUTO, SEARCH_BOX]);
        assert_eq!([go(0, true), go(TOG_AUTO, true), go(AGE7, true)], [TOG_AUTO, AGE7, NAV0]);
    }
    #[test]
    fn setas_acham_o_vizinho() {
        let p = page();
        let go = |from, k| next_arrow(&p, from, k, 1.0, 0).map(|e| e.id);
        assert_eq!([go(AGE1, VK_RIGHT), go(AGE7, VK_DOWN), go(TOG_AUTO, VK_UP), go(NAV0, VK_RIGHT), go(AGE1, VK_LEFT), go(AGE30, VK_RIGHT)], [Some(AGE7), Some(TOG_AUTO), Some(AGE7), Some(AGE1), Some(NAV0), None]);
    }
    #[test]
    fn numeros_nao_se_repetem() { // no C++ a página Teclado tinha o mesmo número do botão de recolher o menu, e o clique nela não abria nada
        assert!(!is_nav(NAV_TOGGLE) && NAV_LAST - NAV0 + 1 == PG_COUNT && NAV0 > GC_OFF && NAV_LAST < TIP0);
        for i in 0..PG_COUNT { assert!(!page_name(i).is_empty()); }
        assert!(search_index().iter().all(|e| (0..PG_COUNT).contains(&e.page)));
    }
}
