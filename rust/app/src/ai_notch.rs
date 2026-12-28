//! Fonte: AiNotch.inc.h (VizuNotch e VizuNotchToast). Dono: B.
//! "Uso de IA" num trilho preso à borda da tela (ideia visual do Codenotch): um anel por IA com o limite de 5 horas; passar o
//! mouse abre o cartão de detalhes ao lado; arrastar move ao longo da borda ou troca de borda. Os dados vêm do ai_battery.
mod logos;
use crate::{ai_battery::{self, NAMES, Provider, State, Usage}, app, island, widgets::{self, draw::{canvas, title}, kit::{destroy, item, layered, popup, track_leave}, Kind}, win::{self, Window, HANDLED}};
use std::{cell::RefCell, path::PathBuf};
use vizu_core::{dib::Dib, error::Res, i18n::t, reg::*, svg, tf, ui::*, win::Target};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Gdi::*}, Media::Audio::*, Storage::FileSystem::SearchPathW, System::{SystemInformation::GetTickCount64, Threading::GetCurrentProcessId}, UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};
use windows_numerics::Vector2;

// ---------- Claude Code: instalar, entrar e renovar o login ----------
pub fn claude_exe() -> Option<PathBuf> {
    let official = ai_battery::home()?.join(r".local\bin\claude.exe");
    if official.exists() { return Some(official); }
    let find = |n: PCWSTR| { let mut b = [0u16; 260]; (unsafe { SearchPathW(None, n, None, Some(&mut b), None) } > 0).then(|| vizu_core::text::path_from_wide(&b)) };
    find(w!("claude.exe")).or_else(|| find(w!("claude.cmd"))) // .cmd: instalação antiga pelo npm
}
/// O login do Claude Code dura poucas horas e só o CLI renova o arquivo. Perto de vencer, roda `claude -p` escondido com a
/// entrada vazia: o próprio Claude Code renova e grava; o Vizu só lê depois. No máximo uma tentativa a cada 15 min.
pub fn renew_if_needed() {
    use std::{os::windows::process::CommandExt, process::{Command, Stdio}, sync::atomic::{AtomicU64, Ordering::SeqCst}, time::{Duration, Instant}};
    static NOT_BEFORE: AtomicU64 = AtomicU64::new(0);
    let now = ai_battery::now_unix_ms();
    if now < NOT_BEFORE.load(SeqCst) { return; }
    let Some(cred) = ai_battery::home().and_then(|h| std::fs::read(h.join(r".claude\.credentials.json")).ok()) else { return };
    let Some(expires) = ai_battery::json_num(&cred, "expiresAt").filter(|e| *e > 0.0) else { return };
    if ai_battery::json_str(&cred, "refreshToken").is_empty() || expires as u64 > now + 10 * 60 * 1000 { return; } // sem login, ou ainda vale por mais de 10 min
    let Some(exe) = claude_exe() else { return };
    NOT_BEFORE.store(now + 15 * 60 * 1000, SeqCst);
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(mut child) = Command::new(exe).arg("-p").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn() else { return };
    let end = Instant::now() + Duration::from_secs(60);
    while let Ok(None) = child.try_wait() {
        if Instant::now() > end { let _ = child.kill(); break; }
        std::thread::sleep(Duration::from_millis(100));
    }
}
/// Terminal que instala o Claude Code (instalador oficial da Anthropic, se faltar) e roda o login. Quem digita é a pessoa; o Vizu não vê nada disso.
pub fn claude_install_and_login() -> Res<()> {
    const BODY: &str = concat!(
        "@echo off\n",
        "chcp 65001 >nul\n",
        "title Vizu - Claude Code\n",
        "set \"PATH=%USERPROFILE%\\.local\\bin;%PATH%\"\n",
        "where claude >nul 2>nul\n",
        "if errorlevel 1 (\n",
        "  echo Instalando o Claude Code com o instalador oficial da Anthropic...\n",
        "  powershell -NoProfile -ExecutionPolicy Bypass -Command \"irm https://claude.ai/install.ps1 | iex\"\n",
        "  set \"PATH=%USERPROFILE%\\.local\\bin;%PATH%\"\n",
        ")\n",
        "where claude >nul 2>nul\n",
        "if errorlevel 1 (\n",
        "  echo.\n",
        "  echo Nao foi possivel instalar o Claude Code. Veja https://claude.com/claude-code\n",
        "  pause\n",
        "  exit /b 1\n",
        ")\n",
        "echo.\n",
        "echo Entre com a sua conta do Claude no navegador que vai abrir.\n",
        "echo Quando o Claude Code abrir aqui, digite /exit e aperte Enter para fechar.\n",
        "echo O widget do Vizu atualiza sozinho em seguida.\n",
        "echo.\n",
        "claude\n",
    );
    let bat = vizu_core::text::temp_dir().join("vizu-claude-code.bat");
    std::fs::write(&bat, BODY.replace('\n', "\r\n"))?;
    if win::open("cmd.exe", &format!("/c \"\"{}\"\"", bat.display())) { Ok(()) } else { Err(windows::core::Error::from_thread().into()) }
}

// ---------- opções ----------
pub fn warn() -> u32 { read_dword("AiWarn", 75).clamp(5, 90) }
pub fn crit() -> u32 { read_dword("AiCrit", 90).min(100).max(warn() + 5) }
/// 0 sempre, 1 ao passar o cursor, 2 oculto.
pub fn show_mode() -> u32 { read_dword("AiShow", 0).min(2) }
/// Anel da semana: 0 não, 1 dentro, 2 fora.
pub fn week_mode() -> u32 { read_dword("AiWeekRing", 0).min(2) }
/// Mostra o que resta em vez do que foi usado.
pub fn shows_left() -> bool { read_bool("AiShowLeft", false) }
fn size() -> f32 { match read_dword("AiSize", 1) { 0 => 0.85, 2 => 1.2, _ => 1.0 } }

/// Os números são os gravados em AiEdge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge { Right, Left, Top, Bottom }
impl Edge {
    fn saved() -> Self { [Self::Right, Self::Left, Self::Top, Self::Bottom][read_dword("AiEdge", 0).min(3) as usize] }
    fn vertical(self) -> bool { matches!(self, Self::Right | Self::Left) }
    fn of_island(self) -> vizu_core::island_live::Edge { use vizu_core::island_live::Edge as I; match self { Self::Right => I::Right, Self::Left => I::Left, Self::Top => I::Top, Self::Bottom => I::Bottom } }
}
const CENTER_POS: u32 = 0x8000_0000;
#[derive(Clone, Copy)]
struct Notch {
    h: Option<HWND>, edge: Edge,
    /// Centro do trilho ao longo da borda e um ponto do monitor escolhido.
    pos: i32, mon: POINT,
    /// IA sob o mouse e cartão aberto (0 Claude, 1 ChatGPT).
    hot: Option<usize>, open: Option<usize>, btn_hot: bool, pressed: bool, dragging: bool, down: POINT, spots: Spots,
    /// "Ao passar o cursor": 0 recolhido na faixa, 1 aberto. De onde, para onde e quando começou.
    ex: f32, from: f32, to: f32, since: Option<u64>,
    /// Leitura anterior (5 h, semana) para o aviso de limite renovado.
    prev: [[Usage; 2]; 2],
}
#[derive(Clone, Copy, Default)]
struct Spots { item: [Rect; 2], btn: Rect, card: Rect }
const NEW: Notch = Notch {
    h: None, edge: Edge::Right, pos: 0, mon: POINT { x: 0, y: 0 }, hot: None, open: None, btn_hot: false, pressed: false, dragging: false, down: POINT { x: 0, y: 0 },
    spots: Spots { item: [NO; 2], btn: NO, card: NO }, ex: 1.0, from: 1.0, to: 1.0, since: None, prev: [[Usage { pct: None, reset: 0 }; 2]; 2],
};
const NO: Rect = Rect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
thread_local! {
    static NOTCH: RefCell<Notch> = const { RefCell::new(NEW) };
    static TOAST: std::cell::Cell<Option<HWND>> = const { std::cell::Cell::new(None) };
}
fn with<T>(f: impl FnOnce(&mut Notch) -> T) -> T { NOTCH.with_borrow_mut(f) }
pub fn window() -> Option<HWND> { with(|n| n.h) }
fn monitor(p: POINT) -> HMONITOR { unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY) } }
impl Notch {
    fn work(&self) -> RECT { win::monitor_info(monitor(self.mon)).rcWork }
    /// Lugar gravado; sem ele, o meio da borda.
    fn load(&mut self) {
        self.edge = Edge::saved();
        self.mon = POINT { x: read_dword("AiMonX", 0) as i32, y: read_dword("AiMonY", 0) as i32 };
        if !widgets::kit::on_monitor(self.mon.x, self.mon.y) { self.mon = POINT::default(); }
        let w = self.work();
        self.pos = match read_dword("AiPos", CENTER_POS) { CENTER_POS => if self.edge.vertical() { (w.top + w.bottom) / 2 } else { (w.left + w.right) / 2 }, p => p as i32 };
    }
}

// ---------- desenho ----------
/// Logo de `which` (0 Claude, 1 ChatGPT) centrada em (cx, cy), com `size` px no lado maior.
pub fn logo(p: &Painter, which: usize, cx: f32, cy: f32, size: f32, c: Color) {
    let (d, vw, vh) = if which == 0 { (logos::CLAUDE, 256.0, 257.0) } else { (logos::OPENAI, 24.0, 24.0) };
    let sc = size / f32::max(vw, vh);
    if let Ok(g) = d2d().and_then(|f| svg::geometry(&f, d, sc, cx - vw * sc / 2.0, cy - vh * sc / 2.0, true)) { p.fill_geometry(&g, c); }
}
/// Anel de progresso: raio `r`, traço `w`, `pct` de 0 a 100 no sentido do relógio, a partir de cima.
pub fn ring(p: &Painter, cx: f32, cy: f32, r: f32, w: f32, pct: f64, track: Color, col: Color) {
    let (Some(tb), Some(b)) = (p.brush(track), p.brush(col)) else { return };
    let at = |a: f32| Vector2 { X: cx + r * a.cos(), Y: cy + r * a.sin() };
    unsafe { p.rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r }, &tb, w, None); }
    let f = (pct / 100.0).clamp(0.0, 1.0) as f32;
    if f <= 0.002 { return; }
    let draw = || -> windows::core::Result<()> { unsafe {
        let fac = d2d()?;
        let g = fac.CreatePathGeometry()?;
        let k = g.Open()?;
        let a0 = -std::f32::consts::FRAC_PI_2;
        let a1 = a0 + if f >= 0.999 { 0.9999 } else { f } * std::f32::consts::TAU;
        k.BeginFigure(at(a0), D2D1_FIGURE_BEGIN_HOLLOW);
        k.AddArc(&D2D1_ARC_SEGMENT { point: at(a1), size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if f > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
        k.EndFigure(D2D1_FIGURE_END_OPEN);
        k.Close()?;
        let st = fac.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, miterLimit: 10.0, ..Default::default() }, None)?;
        p.rt.DrawGeometry(&g, &b, w, &st);
        Ok(())
    } };
    let _ = draw();
}
fn level(pct: f64) -> Color { if pct >= crit() as f64 { rgb(0xFF4D3D) } else if pct >= warn() as f64 { rgb(0xFFB020) } else { rgb(0x2BD97C) } }
/// Porcentagem como a pessoa escolheu ver: usada ou restante.
pub fn shown_pct(used: f64) -> String { format!("{:.0}%", if shows_left() { (100.0 - used).max(0.0) } else { used }) }
pub fn sign_in_text() -> &'static str {
    if claude_exe().is_none() { t("Instalar o Claude Code e entrar", "Install Claude Code and sign in", "Instalar Claude Code e iniciar sesión") } else { t("Entrar no Claude Code", "Sign in to Claude Code", "Iniciar sesión en Claude Code") }
}
/// Claude na cor da marca; ChatGPT em branco.
fn brand(which: usize, white: Color) -> Color { if which == 0 { rgb(0xD97757) } else { white } }
fn needs_sign_in(which: usize, a: &Provider) -> bool { which == 0 && matches!(a.state, State::NoLogin | State::Expired) }
const INK: u32 = 0x0E0E10; // o trilho é sempre escuro, como um notch

/// O desenho, onde clicar, e o comprimento do trilho ao longo da borda.
fn draw(n: &Notch, ai: &[Provider; 2], s: f32) -> Res<(Dib, Spots, f32)> {
    let sr = s * size(); // o trilho muda de tamanho; o cartão fica no normal para o texto ser legível
    let (vert, week) = (n.edge.vertical(), week_mode());
    let open = n.open.filter(|_| n.ex >= 0.999);
    let ch = if week == 2 { 86.0 } else { 74.0 } * sr; // altura de um item (anel e número)
    let full = if vert { (if week == 2 { 66.0 } else { 62.0 }) * sr } else { ch - 4.0 * sr };
    let (pad, card_w, gap, m, strip) = (10.0 * sr, 262.0 * s, 8.0 * s, 14.0 * s, 6.0 * s);
    let thick = strip + (full - strip) * n.ex;
    let len = pad * 2.0 + ch * 2.0;
    let card_h = open.map_or(0.0, |i| {
        let a = &ai[i];
        let rows = if a.fetched > 0 { [a.h5, a.week].iter().filter(|u| u.pct.is_some()).count() } else { 0 };
        (40.0 + rows as f32 * 52.0 + if a.state != State::Ok { 36.0 } else { 0.0 } + if needs_sign_in(i, a) { 44.0 } else { 0.0 } + 12.0) * s
    });
    let (rw, rh) = if vert { (thick, len) } else { (len, thick) };
    let (w, h) = if open.is_none() { (rw, rh) } else if vert { (rw + gap + card_w + m, rh.max(card_h + 2.0 * m)) } else { (rw.max(card_w + 2.0 * m), rh + gap + card_h + m) };
    let cv = canvas(w, h)?;
    let rt = cv.rt.clone();
    let mut th = (*app::theme()).clone();
    th.dark = true;
    let (p, pr) = (Painter::new(&rt, &th, s)?, Painter::new(&rt, &th, sr)?);
    let (bg, line, text, text2, track) = (rgba(INK, 0.97), rgba(0xFFFFFF, 0.10), rgba(0xFFFFFF, 0.96), rgba(0xFFFFFF, 0.58), rgba(0xFFFFFF, 0.12));
    let r = (13.75 * sr).min(thick + 13.75 * sr * n.ex); // os cantos do lado da borda ficam fora da janela
    let rail = match n.edge {
        Edge::Right => rect(w - rw, (h - rh) / 2.0, w + r, (h + rh) / 2.0), Edge::Left => rect(-r, (h - rh) / 2.0, rw, (h + rh) / 2.0),
        Edge::Top => rect((w - rw) / 2.0, -r, (w + rw) / 2.0, rh), Edge::Bottom => rect((w - rw) / 2.0, h - rh, (w + rw) / 2.0, h + r),
    };
    p.fill(rail, r, bg); // alfa alto também na faixa recolhida: a janela em camadas só recebe o mouse onde há pixel
    p.stroke(rail, r, line, s);
    let mut spots = Spots::default();
    if n.ex < 0.999 { if n.ex <= 0.001 { spots.item[0] = rail; } } // recolhido: a faixa inteira conta como item para abrir
    else { for (i, a) in ai.iter().enumerate() {
        let at = i as f32 * ch;
        let cut = |e| if n.edge == e { r } else { 0.0 };
        let it = if vert { rect(rail.left + cut(Edge::Left), rail.top + pad + at, rail.right - cut(Edge::Right), rail.top + pad + at + ch) }
            else { rect(rail.left + pad + at, rail.top + cut(Edge::Top), rail.left + pad + at + ch, rail.bottom - cut(Edge::Bottom)) };
        spots.item[i] = it;
        let read = |u: Usage| u.pct.filter(|_| a.fetched > 0);
        let (h5, wk) = (read(a.h5), read(a.week));
        if n.hot == Some(i) || open == Some(i) { p.fill(rect(it.left + 5.0 * s, it.top + 3.0 * s, it.right - 5.0 * s, it.bottom - 3.0 * s), 6.0 * s, rgba(0xFFFFFF, 0.06)); }
        let top = if vert { it.top } else { (it.top + it.bottom) / 2.0 - ch / 2.0 };
        let (cx, cy) = ((it.left + it.right) / 2.0, top + if week == 2 { 32.0 } else { 27.0 } * sr);
        p.circle(cx, cy, if week == 1 { 12.0 } else { 17.0 } * sr, rgba(0xFFFFFF, 0.07)); // anel da semana por dentro: o fundo e a logo diminuem
        ring(&p, cx, cy, 20.0 * sr, 3.0 * sr, h5.unwrap_or(0.0), track, h5.map_or(track, level));
        if week > 0 { ring(&p, cx, cy, if week == 1 { 15.0 } else { 25.0 } * sr, 2.0 * sr, wk.unwrap_or(0.0), rgba(0xFFFFFF, 0.08), fade(wk.map_or(track, level), 0.7)); }
        logo(&p, i, cx, cy, if week == 1 { 13.0 } else { 18.0 } * sr, if h5.is_some() { brand(i, text) } else { text2 });
        let ty = cy + if week == 2 { 29.0 } else { 24.0 } * sr;
        pr.text(&h5.map_or(if a.state == State::Reading { "…".into() } else { "—".into() }, shown_pct), rect(it.left, ty, it.right, ty + 18.0 * sr), 12.0, if h5.is_some() { text } else { text2 }, BOLD, CENTER);
    } }
    if let Some(i) = open {
        let (a, it) = (&ai[i], spots.item[i]);
        let (mx, my) = ((it.left + it.right) / 2.0, (it.top + it.bottom) / 2.0);
        let (cx, cy) = match n.edge {
            Edge::Right => (rail.left - gap - card_w, my - card_h / 2.0), Edge::Left => (rail.right + gap, my - card_h / 2.0),
            Edge::Top => (mx - card_w / 2.0, rail.bottom + gap), Edge::Bottom => (mx - card_w / 2.0, rail.top - gap - card_h),
        };
        let (cx, cy) = (cx.min(w - card_w - m * 0.5).max(m * 0.5), cy.min(h - card_h - m * 0.5).max(m * 0.5));
        let card = rect(cx, cy, cx + card_w, cy + card_h);
        spots.card = card;
        p.fill(card, 6.0 * s, bg);
        p.stroke(card, 6.0 * s, line, s);
        let (x, xr, mut y) = (card.left + 16.0 * s, card.right - 16.0 * s, card.top + 16.0 * s);
        logo(&p, i, x + 8.0 * s, y + 11.0 * s, 16.0 * s, brand(i, text));
        title(&p, if i == 0 { t("Uso do Claude", "Claude usage", "Uso de Claude") } else { t("Uso do ChatGPT", "ChatGPT usage", "Uso de ChatGPT") }, rect(x + 24.0 * s, y, xr, y + 22.0 * s), 20.0, text);
        y += 32.0 * s;
        let first = if i == 0 { t("Sessão atual (5 h)", "Current session (5h)", "Sesión actual (5 h)") } else { t("Limite de 5 h", "5-hour limit", "Límite de 5 h") };
        for (name, u) in [(first, a.h5), (t("Semanal", "Weekly", "Semanal"), a.week)] {
            let Some(v) = u.pct.filter(|_| a.fetched > 0) else { continue };
            p.text(name, rect(x, y, xr, y + 16.0 * s), 11.0, text, SEMI_BOLD, LEFT);
            p.text(&ai_battery::reset_text(u.reset), rect(x, y, xr, y + 16.0 * s), 12.0, text2, NORMAL, RIGHT);
            p.fill(rect(x, y + 22.0 * s, xr, y + 26.0 * s), 2.0 * s, track);
            let wv = (xr - x) * (v / 100.0).clamp(0.0, 1.0) as f32;
            if wv > 0.0 { p.fill(rect(x, y + 22.0 * s, x + wv.max(4.0 * s), y + 26.0 * s), 2.0 * s, level(v)); }
            let left = (100.0 - v).max(0.0);
            p.text(&tf!(("{:.0}% usado · {:.0}% restante", "{:.0}% used · {:.0}% left", "{:.0}% usado · {:.0}% restante"), v, left), rect(x, y + 30.0 * s, xr, y + 46.0 * s), 12.0, text2, NORMAL, LEFT);
            y += 52.0 * s;
        }
        if a.state != State::Ok { p.text(ai_battery::state_text(a.state, i), rect(x, y + 4.0 * s, xr, y + 32.0 * s), 12.0, if a.fetched > 0 { text2 } else { text }, NORMAL, LEFT); y += 36.0 * s; }
        if needs_sign_in(i, a) {
            spots.btn = rect(x, y, xr, y + 34.0 * s);
            p.fill(spots.btn, 8.0 * s, rgba(0xFFFFFF, if n.btn_hot { 0.92 } else { 0.85 }));
            p.text(sign_in_text(), spots.btn, 12.0, rgb(INK), SEMI_BOLD, CENTER);
        }
    }
    drop((p, pr));
    Ok((cv.finish()?, spots, len))
}
pub fn render() {
    let n = with(|n| { if n.ex < 0.999 { n.open = None; } *n });
    let Some(h) = n.h else { return };
    let s = win::scale(h);
    let Ok((d, spots, len)) = draw(&n, &ai_battery::usage(), s) else { return };
    with(|n| n.spots = spots);
    // encostado na borda da área de trabalho, centrado em `pos`, sem cobrir a ilha
    let (wk, size, half) = (n.work(), d.size(), (len / 2.0) as i32);
    let (lo, hi, side) = if n.edge.vertical() { (wk.top, wk.bottom, size.cy) } else { (wk.left, wk.right, size.cx) };
    let c = if island::on_monitor(monitor(n.mon)) { island::out_of_way(n.edge.of_island(), lo, hi, len as i32, s, n.pos) } else { n.pos };
    let along = (c.min(hi - half).max(lo + half) - side / 2).min(hi - side).max(lo);
    let (x, y) = match n.edge { Edge::Right => (wk.right - size.cx, along), Edge::Left => (wk.left, along), Edge::Top => (along, wk.top), Edge::Bottom => (along, wk.bottom - size.cy) };
    win::present(h, &d, x, y, 255);
}

// ---------- aviso de limite renovado ----------
struct Toast;
impl Window for Toast {
    const CLASS: PCWSTR = w!("VizuNotchToast");
    fn message(h: HWND, msg: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_TIMER | WM_LBUTTONUP => { destroy(h); HANDLED } // fecha sozinho em 8 s ou com um clique
            WM_SETCURSOR => { win::set_cursor(IDC_HAND); Some(LRESULT(1)) }
            WM_DESTROY => { if TOAST.get() == Some(h) { TOAST.set(None); } HANDLED }
            _ => None,
        }
    }
}
fn toast_draw(which: usize, week: bool, s: f32) -> Res<Dib> {
    let cv = canvas(300.0 * s, 66.0 * s)?;
    let (rt, w, h) = (cv.rt.clone(), cv.w as f32, cv.h as f32);
    let mut th = (*app::theme()).clone();
    th.dark = true;
    let p = Painter::new(&rt, &th, s)?;
    let card = rect(0.5, 0.5, w - 0.5, h - 0.5);
    p.fill(card, 6.0 * s, rgba(INK, 0.97));
    p.stroke(card, 6.0 * s, rgba(0xFFFFFF, 0.10), s);
    logo(&p, which, 32.0 * s, h / 2.0, 24.0 * s, brand(which, rgb(0xFFFFFF)));
    let n = NAMES[which];
    let text = if week { tf!(("Limite semanal do {} renovado", "{} weekly limit renewed", "Límite semanal de {} renovado"), n) } else { tf!(("Limite de 5 h do {} renovado", "{} 5-hour limit renewed", "Límite de 5 h de {} renovado"), n) };
    let (x, xr) = (52.0 * s, w - 12.0 * s); // depois da logo: 32 + 12 dela + 8 de respiro
    p.text(&text, rect(x, 12.0 * s, xr, 33.0 * s), 14.0, rgba(0xFFFFFF, 0.96), BOLD, LEFT);
    p.text(t("Você está com 100% de novo", "You're back to 100%", "Vuelves a tener el 100%"), rect(x, 36.0 * s, xr, 52.0 * s), 12.0, rgba(0xFFFFFF, 0.58), NORMAL, LEFT);
    drop(p);
    cv.finish()
}
/// `which`: 0 Claude, 1 ChatGPT. `kind`: 0 limite de 5 h, 1 semanal. `preview`: amostra pedida nas Configurações (sempre mostra).
pub fn toast_show(which: u32, kind: u32, preview: bool) {
    let mut n = with(|n| *n);
    if n.h.is_none() { n.load(); } // sem o trilho: usa a posição salva
    if !preview && fullscreen_on(monitor(n.mon)) { return; }
    if let Some(h) = TOAST.take() { destroy(h); }
    let h = match layered::<Toast>(WS_EX_TOPMOST, "Vizu") { Ok(h) => h, Err(e) => return app::show(Err(e)) };
    TOAST.set(Some(h));
    let s = win::scale(h);
    let Ok(d) = toast_draw(which.min(1) as usize, kind == 1, s) else { return destroy(h) };
    // perto do trilho, para dentro da tela
    let (wk, size, off) = (n.work(), d.size(), (84.0 * s) as i32);
    let y = (n.pos - size.cy / 2).min(wk.bottom - size.cy).max(wk.top);
    let x = (n.pos - size.cx / 2).min(wk.right - size.cx).max(wk.left);
    let (x, y) = match n.edge { Edge::Right => (wk.right - off - size.cx, y), Edge::Left => (wk.left + off, y), Edge::Top => (x, wk.top + off), Edge::Bottom => (x, wk.bottom - off - size.cy) };
    win::present(h, &d, x, y, 255);
    unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
    win::timer(h, 1, 8000);
    if read_bool("AiResetSound", true) { unsafe { let _ = PlaySoundW(w!("SystemNotification"), None, SND_ALIAS | SND_ASYNC); } }
}
/// Quais limites renovaram: tinham passado de 10%, a data de renovação avançou e o uso está abaixo de 5%.
fn renewed(prev: &mut [[Usage; 2]; 2], ai: &[Provider; 2]) -> Vec<(usize, usize)> {
    let mut v = vec![];
    for (i, a) in ai.iter().enumerate().filter(|(_, a)| a.fetched > 0) {
        for (k, now) in [a.h5, a.week].into_iter().enumerate() {
            let Some(pct) = now.pct else { continue };
            let old = std::mem::replace(&mut prev[i][k], now);
            if old.pct.is_some_and(|p| p >= 10.0) && pct < 5.0 && now.reset > old.reset { v.push((i, k)); }
        }
    }
    v
}

// ---------- janela ----------
/// O programa em primeiro plano cobre este monitor inteiro (vídeo, jogo, apresentação)? A área de trabalho e o Windows não contam.
pub fn fullscreen_on(m: HMONITOR) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || !win::visible(fg) || IsIconic(fg).as_bool() { return false; }
        let mut pid = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == GetCurrentProcessId() || matches!(win::class_of(fg).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow") { return false; }
        if MonitorFromWindow(fg, MONITOR_DEFAULTTONULL) != m { return false; }
        let (r, a) = (win::window_rect(fg), win::monitor_info(m).rcMonitor);
        r.left <= a.left && r.top <= a.top && r.right >= a.right && r.bottom >= a.bottom
    }
}
/// Mostra ou esconde conforme "Exibição" e a tela cheia. A janela fica criada e o tempo de 1 min continua: é ele que a traz de volta.
fn update_visible() {
    let n = with(|n| *n);
    let Some(h) = n.h else { return };
    let show = show_mode() != 2 && !(read_bool("AiHideFull", true) && fullscreen_on(monitor(n.mon)));
    if show == win::visible(h) { return; }
    unsafe {
        if show {
            render();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            top(h);
        } else {
            with(|n| (n.open, n.hot) = (None, None));
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}
fn top(h: HWND) { unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
/// Abre (1) ou recolhe (0) no modo "ao passar o cursor", com uma animação curta.
fn expand(h: HWND, to: f32) {
    let start = with(|n| { if n.to == to && (n.ex == to || n.since.is_some()) { return false; } (n.from, n.to, n.since) = (n.ex, to, Some(unsafe { GetTickCount64() })); true });
    if start { win::timer(h, GROW, 15); }
}
/// Relê os ajustes e reposiciona (NotchApply).
pub fn apply() {
    let Some(h) = window() else { return };
    win::kill_timer(h, FOLD);
    let ex = if show_mode() == 1 { 0.0 } else { 1.0 };
    with(|n| if n.to != ex || ex == 1.0 { (n.ex, n.from, n.to, n.since) = (ex, ex, ex, None); });
    render();
    update_visible();
}
/// Volta para o meio da borda atual; se o monitor salvo não existe mais, vai para a borda direita do principal.
pub fn recenter() {
    if !widgets::kit::on_monitor(read_dword("AiMonX", 0) as i32, read_dword("AiMonY", 0) as i32) { for k in ["AiEdge", "AiMonX", "AiMonY"] { write_dword(k, 0); } }
    write_dword("AiPos", CENTER_POS);
    if window().is_some() { enable(false); enable(true); }
}
/// Mesmos números gravados em AiEdge (o arrastar faz o mesmo).
pub fn set_edge(edge: u32) {
    write_dword("AiEdge", edge.min(3));
    write_dword("AiPos", CENTER_POS);
    if window().is_some() { enable(false); enable(true); }
}
pub fn enable(on: bool) {
    if !on { if let Some(h) = with(|n| n.h.take()) { destroy(h); } return; }
    if window().is_some() { return apply(); }
    let h = match layered::<Win>(WS_EX_TOPMOST, "Vizu") { Ok(h) => h, Err(e) => return app::show(Err(e)) };
    let ex = if show_mode() == 1 { 0.0 } else { 1.0 };
    with(|n| { *n = Notch { h: Some(h), prev: n.prev, ex, from: ex, to: ex, ..NEW }; n.load(); }); // a leitura anterior sobrevive a recriar a janela
    ai_battery::refresh_usage(Target::new(h), false);
    render();
    win::timer(h, TICK, 60_000);
    update_visible();
}
/// Arrastando: vai para a borda mais perto do cursor, no monitor do cursor.
fn drag_to(c: POINT) {
    let w = win::monitor_info(unsafe { MonitorFromPoint(c, MONITOR_DEFAULTTONEAREST) }).rcWork;
    let edge = [(Edge::Right, w.right - c.x), (Edge::Left, c.x - w.left), (Edge::Top, c.y - w.top), (Edge::Bottom, w.bottom - c.y)].into_iter().min_by_key(|x| x.1).map_or(Edge::Right, |x| x.0);
    with(|n| (n.edge, n.mon, n.pos) = (edge, c, if edge.vertical() { c.y } else { c.x }));
    render();
}

const TICK: usize = 1;
/// Animação de abrir e recolher (~150 ms).
const GROW: usize = 2;
/// 800 ms fora do trilho e do cartão: recolhe.
const FOLD: usize = 3;
/// 400 ms fora: fecha o cartão.
const LEAVE: usize = 4;
struct Win;
impl Window for Win {
    const CLASS: PCWSTR = w!("VizuNotch");
    fn message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        if window() != Some(h) { return None; }
        let p = win::point(lp);
        match msg {
            WM_TIMER => {
                match wp.0 {
                    TICK => { ai_battery::refresh_usage(Target::new(h), false); update_visible(); render(); } // o "volta em…" anda
                    GROW => {
                        let done = with(|n| {
                            let k = n.since.map_or(1.0, |t| ((unsafe { GetTickCount64() } - t) as f32 * anim_speed() / 150.0).min(1.0));
                            n.ex = if k >= 1.0 { n.to } else { n.from + (n.to - n.from) * (1.0 - (1.0 - k) * (1.0 - k)) };
                            if k >= 1.0 { n.since = None; }
                            k >= 1.0
                        });
                        if done { win::kill_timer(h, GROW); }
                        render();
                    }
                    FOLD => {
                        win::kill_timer(h, FOLD);
                        if unsafe { WindowFromPoint(win::cursor()) } != h && !with(|n| n.pressed) && show_mode() == 1 { with(|n| (n.open, n.hot, n.btn_hot) = (None, None, false)); expand(h, 0.0); }
                    }
                    LEAVE => { win::kill_timer(h, LEAVE); with(|n| (n.open, n.hot, n.btn_hot) = (None, None, false)); render(); }
                    _ => {}
                }
                HANDLED
            }
            ai_battery::FRESH => {
                let got = with(|n| renewed(&mut n.prev, &ai_battery::usage()));
                if read_bool("AiResetNotify", true) { for (i, k) in got { toast_show(i as u32, k as u32, false); } }
                render();
                HANDLED
            }
            WM_MOUSEMOVE => { moved(h, p); HANDLED }
            WM_MOUSELEAVE => {
                let open = with(|n| { (n.hot, n.btn_hot) = (None, false); n.open.is_some() });
                if open { win::timer(h, LEAVE, 400); }
                if show_mode() == 1 { win::timer(h, FOLD, 800); }
                HANDLED
            }
            WM_SETCURSOR => { win::set_cursor(with(|n| if n.btn_hot { IDC_HAND } else if n.dragging { IDC_SIZEALL } else { IDC_ARROW })); Some(LRESULT(1)) }
            WM_LBUTTONDOWN => { with(|n| (n.pressed, n.down) = (true, p)); unsafe { SetCapture(h); } HANDLED }
            WM_LBUTTONUP => {
                let n = with(|n| { let old = *n; (n.pressed, n.dragging) = (false, false); old });
                unsafe { let _ = ReleaseCapture(); }
                if n.dragging {
                    for (k, v) in [("AiEdge", n.edge as u32), ("AiPos", n.pos as u32), ("AiMonX", n.mon.x as u32), ("AiMonY", n.mon.y as u32)] { write_dword(k, v); }
                    render();
                } else if n.pressed {
                    if n.btn_hot && hit(&n.spots.btn, p) { app::show(claude_install_and_login()); }
                    else if n.spots.item.iter().any(|r| hit(r, p)) { ai_battery::refresh_usage(Target::new(h), true); } // clique no anel: atualiza agora
                }
                HANDLED
            }
            WM_RBUTTONUP => {
                with(|n| n.open = None);
                render();
                let v = [item(1, t("Atualizar agora", "Refresh now", "Actualizar ahora")), item(2, t("Recentralizar", "Recenter", "Recentrar")), item(3, t("Ocultar widget", "Hide widget", "Ocultar widget"))];
                match popup(h, &v) {
                    1 => ai_battery::refresh_usage(Target::new(h), true),
                    2 => { Target::new(h).post(WM_APP + 72, 0, 0); }
                    3 => { write_dword(Kind::Ai.key(), 0); Target::new(h).post(WM_APP + 70, 0, 0); }
                    _ => {}
                }
                HANDLED
            }
            m if m == WM_APP + 70 => { enable(false); HANDLED }
            m if m == WM_APP + 72 => { recenter(); HANDLED } // fora do menu: a janela é recriada
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => { render(); None }
            _ => None,
        }
    }
}
fn moved(h: HWND, p: POINT) {
    track_leave(h);
    win::kill_timer(h, FOLD);
    if show_mode() == 1 && with(|n| n.to < 1.0 && !n.pressed) { return expand(h, 1.0); } // chegou na faixa: abre
    enum Do { Nothing, Drag, Draw { opened: bool, leaving: bool } }
    let what = with(|n| {
        if n.ex < 0.999 && !n.dragging { return Do::Nothing; }
        if n.pressed && !n.dragging && ((p.x - n.down.x).abs() > 5 || (p.y - n.down.y).abs() > 5) { (n.dragging, n.open, n.hot) = (true, None, None); }
        if n.dragging { return Do::Drag; }
        let hot = n.spots.item.iter().position(|r| hit(r, p));
        let on_card = n.open.is_some() && hit(&n.spots.card, p);
        let btn = on_card && hit(&n.spots.btn, p);
        let changed = (hot, btn) != (n.hot, n.btn_hot);
        (n.hot, n.btn_hot) = (hot, btn);
        let opened = hot.is_some() && hot != n.open;
        if opened { n.open = hot; }
        if changed || opened { Do::Draw { opened, leaving: hot.is_none() && !on_card && n.open.is_some() } } else { Do::Nothing }
    });
    match what {
        Do::Drag => drag_to(win::cursor()),
        Do::Draw { opened, leaving } => {
            if opened { top(h); }
            if leaving { win::timer(h, LEAVE, 400); } else { win::kill_timer(h, LEAVE); } // fora do trilho e do cartão: fecha com um respiro
            render();
        }
        Do::Nothing => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(pct: f64, reset: u64) -> Provider { Provider { h5: Usage { pct: Some(pct), reset }, week: Usage { pct: Some(40.0), reset: 9 }, state: State::Ok, fetched: 1, ..Default::default() } }
    #[test]
    fn avisa_so_quando_renova() {
        let mut prev = NEW.prev;
        for (a, want) in [(read(50.0, 1), vec![]), (read(2.0, 1), vec![]), (read(50.0, 1), vec![]), (read(1.0, 2), vec![(0, 0)]), (read(1.0, 3), vec![])] { assert_eq!(renewed(&mut prev, &[a, Provider::default()]), want); }
    }
    #[test]
    fn desenha_todos_os_lados() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        let _com = vizu_core::win::Com::sta();
        assert_eq!((warn(), crit()), (75, 90));
        write_dword("AiWarn", 90);
        write_dword("AiCrit", 10);
        assert_eq!((warn(), crit()), (90, 95));
        let ai = [Provider { state: State::Expired, ..Default::default() }, read(97.0, u64::MAX)];
        for edge in [Edge::Right, Edge::Left, Edge::Top, Edge::Bottom] { for week in 0..3 {
            write_dword("AiWeekRing", week);
            let (closed, sp, len) = draw(&Notch { edge, ex: 0.0, ..NEW }, &ai, 1.0).unwrap();
            assert!((if edge.vertical() { closed.size().cx } else { closed.size().cy }) == 6 && sp.item[0] != NO && sp.item[1] == NO && len > 100.0);
            for open in 0..2 {
                let (d, sp, _) = draw(&Notch { edge, open: Some(open), ..NEW }, &ai, 1.25).unwrap();
                assert!(d.size().cx > 0 && sp.card != NO && (sp.btn != NO) == (open == 0));
            }
        } }
        toast_draw(1, true, 1.0).unwrap();
        assert!(!logos::CLAUDE.is_empty() && vizu_core::svg::parse(logos::OPENAI).len() > 20);
    }
}
