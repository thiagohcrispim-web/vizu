//! Fonte: MusicUi.inc.h (widget de música) e o atalho Tocar/pausar (PlayShortcut do Vizu.cpp 3110-3115). Dono: B.
//! Desenho: docs/widget-musica-prototipo.html. Os dados vêm do media::Engine, que lê a cada 1 s numa thread própria.
//! Regiões clicáveis: 0 anterior, 1 tocar/pausar, 2 próxima, 3 posição, 4 barrinhas (troca de player), 10 em diante um chip por player.
use crate::{app, island, widgets::{self, draw::{canvas, highlight, surface, Bar, bar_height, MARGIN}, kit::destroy, Kind}, win};
use std::cell::{Cell, RefCell};
use vizu_core::{error::Res, i18n::t, media::*, reg::read_bool, text::{eq_ignore_case, wide_z}, ui::{kit::Palette, *}, win::now_ms};
use windows::{core::{w, PWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM}, UI::{Controls::*, WindowsAndMessaging::*}}};
use windows_numerics::{Matrix3x2, Vector2};

pub const PREV: usize = 0;
pub const PLAY: usize = 1;
pub const NEXT: usize = 2;
pub const SEEK: usize = 3;
const WHO: usize = 4;
const CHIP: usize = 10;
thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::default();
    static CHOSEN: RefCell<String> = const { RefCell::new(String::new()) }; // player escolhido pela pessoa (vazio = o atual do Windows)
    static LAST: RefCell<(u32, Snapshot)> = RefCell::default(); // leituras seguidas sem player, e a última boa
    static TIP: RefCell<Option<(HWND, HWND, String)>> = const { RefCell::new(None) }; // dica, dona e texto
    static WAVING: Cell<bool> = const { Cell::new(false) };
}
pub fn snapshot() -> Snapshot { ENGINE.with_borrow(Engine::get) }
pub fn send(app: &str, cmd: Cmd) { ENGINE.with_borrow(|e| e.send(app, cmd)); }
/// O player que o widget e a ilha mostram: o escolhido, se ainda estiver aberto; senão o atual do Windows.
pub fn pick(s: &Snapshot) -> Option<&Player> { CHOSEN.with_borrow(|c| s.players.iter().find(|p| !c.is_empty() && p.app == *c)).or_else(|| s.now()) }
/// Liga o motor enquanto o widget ou a ilha precisar (MusicSync).
pub fn sync() {
    let want = widgets::window(Kind::Music).is_some() || island::wants_music();
    if ENGINE.with_borrow(Engine::running) == want { return; }
    if want { ENGINE.with_borrow_mut(Engine::start); } else { drop(ENGINE.take()); }
}
/// Atalho: o player que o widget e a ilha mostram; com os dois desligados, a tecla de mídia do Windows.
pub fn play_pause() -> Res<()> {
    const PLAY_PAUSE: isize = 14; // APPCOMMAND_MEDIA_PLAY_PAUSE
    let snap = snapshot();
    if let Some(p) = pick(&snap) { send(&p.app, p.toggle_cmd()); }
    else if let Some(bar) = win::find(w!("Shell_TrayWnd")) { unsafe { PostMessageW(Some(bar), WM_APPCOMMAND, WPARAM(app::main_wnd().0 as usize), LPARAM(PLAY_PAUSE << 16))? } }
    Ok(())
}

/// Nome curto a partir do AppUserModelId (Spotify.exe -> Spotify; MSEdge -> Edge).
pub fn app_name(app: &str) -> String {
    let n = app.split_once('!').map_or(app, |x| x.1); // pacote da Store: ...!App
    let n = n.rsplit(['\\', '/']).next().unwrap_or_default();
    let n = if n.len() > 4 && n.to_ascii_lowercase().ends_with(".exe") { &n[..n.len() - 4] } else { n };
    match n {
        _ if eq_ignore_case(n, "MSEdge") => "Edge".into(),
        _ if eq_ignore_case(n, "Chrome") => "Chrome".into(),
        _ if n.is_empty() || eq_ignore_case(n, "App") => t("Player", "Player", "Reproductor").into(),
        _ => n.chars().take(18).collect(),
    }
}
/// 100 ns -> "3:07".
pub fn time_text(v: i64) -> String { let s = v / 10_000_000; format!("{}:{:02}", s / 60, s % 60) }
pub fn untitled() -> &'static str { t("Sem título", "Untitled", "Sin título") }
fn title_of(p: &Player) -> &str { if p.title.is_empty() { untitled() } else { &p.title } }

fn shape(p: &Painter, pts: &[(f32, f32)], c: Color) {
    let make = || -> windows::core::Result<ID2D1PathGeometry> {
        unsafe {
            let g = d2d()?.CreatePathGeometry()?;
            let k = g.Open()?;
            let v = |q: (f32, f32)| Vector2 { X: q.0, Y: q.1 };
            k.BeginFigure(v(pts[0]), D2D1_FIGURE_BEGIN_FILLED);
            for q in &pts[1..] { k.AddLine(v(*q)); }
            k.EndFigure(D2D1_FIGURE_END_CLOSED);
            k.Close()?;
            Ok(g)
        }
    };
    if let Ok(g) = make() { p.fill_geometry(&g, c); }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph { Prev, Play, Pause, Next }
/// Triângulos e barras cheios (os ícones Feather são contornos). Centrado em (cx, cy), tamanho d.
pub fn glyph(p: &Painter, kind: Glyph, cx: f32, cy: f32, d: f32, c: Color) {
    let h = d / 2.0;
    match kind {
        Glyph::Play => return shape(p, &[(cx - h * 0.7, cy - h), (cx + h, cy), (cx - h * 0.7, cy + h)], c),
        Glyph::Pause => {
            p.fill(rect(cx - h * 0.8, cy - h, cx - h * 0.2, cy + h), d * 0.06, c);
            return p.fill(rect(cx + h * 0.2, cy - h, cx + h * 0.8, cy + h), d * 0.06, c);
        }
        _ => {}
    }
    let dir = if kind == Glyph::Next { 1.0 } else { -1.0 };
    shape(p, &[(cx - dir * h * 0.75, cy - h * 0.85), (cx + dir * h * 0.45, cy), (cx - dir * h * 0.75, cy + h * 0.85)], c);
    let (a, b) = (cx + dir * h * 0.5, cx + dir * h * 0.78);
    p.fill(rect(a.min(b), cy - h * 0.85, a.max(b), cy + h * 0.85), d * 0.04, c);
}
/// Capa com cantos arredondados, cortando o excesso (a de vídeo 16:9 fica centralizada); sem capa, uma nota musical.
pub fn cover(p: &Painter, pl: &Player, r: Rect, rad: f32, empty: Color, icon: Color, alpha: f32) {
    let (rw, rh) = (r.right - r.left, r.bottom - r.top);
    let brush = |c: &Cover| -> windows::core::Result<ID2D1BitmapBrush> {
        let (w, h) = (c.w as f32, c.h as f32);
        let sc = (rw / w).max(rh / h);
        unsafe {
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, ..Default::default() };
            let bmp = p.rt.CreateBitmap(D2D_SIZE_U { width: c.w, height: c.h }, Some(c.bgra.as_ptr() as _), c.w * 4, &bp)?;
            let b = p.rt.CreateBitmapBrush(&bmp, None, None)?;
            b.SetTransform(&Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: r.left + (rw - w * sc) / 2.0, M32: r.top + (rh - h * sc) / 2.0 });
            b.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
            b.SetOpacity(alpha);
            Ok(b)
        }
    };
    let ok = |c: &&std::sync::Arc<Cover>| c.w > 0 && c.h > 0 && c.bgra.len() >= c.w as usize * c.h as usize * 4;
    if let Some(b) = pl.cover.as_ref().filter(ok).and_then(|c| brush(c).ok()) { return p.fill_brush(&r, rad, &b); }
    p.fill(r, rad, empty);
    let (u, cx, cy) = (rh / 24.0, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    p.fill(rect(cx - 5.0 * u, cy + u, cx + u, cy + 7.0 * u), 3.0 * u, icon);
    p.fill(rect(cx - 0.5 * u, cy - 7.0 * u, cx + u, cy + 4.0 * u), 0.5 * u, icon);
    p.fill(rect(cx - 0.5 * u, cy - 7.0 * u, cx + 5.0 * u, cy - 4.5 * u), u, icon);
}

/// Dica da versão anexada (título, artista, player e tempo): a do Windows, presa à janela do widget. Vazio tira.
fn tip(owner: HWND, text: &str) {
    let old = TIP.with_borrow(|t| t.clone()).filter(|(h, o, _)| *o == owner && unsafe { IsWindow(Some(*h)) }.as_bool()); // recriada com o widget
    if old.as_ref().is_some_and(|(_, _, now)| now == text) { return; } // a animação redesenha várias vezes por segundo
    if text.is_empty() { TIP.set(None); if let Some((h, ..)) = old { destroy(h); } return; }
    let mut z = wide_z(text);
    let ti = TTTOOLINFOW { cbSize: size_of::<TTTOOLINFOW>() as u32, uFlags: TTF_IDISHWND | TTF_SUBCLASS, hwnd: owner, uId: owner.0 as usize, lpszText: PWSTR(z.as_mut_ptr()), ..Default::default() };
    let say = |h, m, v: LPARAM| unsafe { SendMessageW(h, m, None, Some(v)); };
    let info = LPARAM(&ti as *const _ as isize);
    let h = if let Some((h, ..)) = old { say(h, TTM_UPDATETIPTEXTW, info); h } else { // atualiza o tempo mesmo com a dica aberta
        let ic = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_WIN95_CLASSES };
        let made = unsafe {
            let _ = InitCommonControlsEx(&ic);
            CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE, TOOLTIPS_CLASSW, None, WS_POPUP | WINDOW_STYLE(TTS_NOPREFIX | TTS_ALWAYSTIP), CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, Some(owner), None, Some(app::inst()), None)
        };
        let Ok(h) = made else { return };
        say(h, TTM_SETMAXTIPWIDTH, LPARAM(420));
        say(h, TTM_ADDTOOLW, info);
        h
    };
    TIP.set(Some((h, owner, text.into())));
}
fn wave(h: HWND, on: bool) { // liga ou para a animação das barrinhas
    if WAVING.replace(on) != on { if on { win::timer(h, widgets::WAVE, 40); } else { win::kill_timer(h, widgets::WAVE); } }
}
/// O que cada botão pode fazer agora e o desenho dele.
fn controls(p: &Player) -> [(bool, Glyph); 3] { [(p.can.prev, Glyph::Prev), (p.can_play(), if p.playing { Glyph::Pause } else { Glyph::Play }), (p.can.next, Glyph::Next)] }
fn thread_line(p: &Painter, r: Rect, rad: f32, back: Color, front: Color, f: f32) {
    p.fill(r, rad, back);
    if f > 0.0 { p.fill(rect(r.left, r.top, r.left + (r.right - r.left) * f.min(1.0), r.bottom), rad, front); }
}

/// Desenha e mostra. Devolve as regiões clicáveis, ou None se não desenhou.
pub fn render(h: HWND, docked: bool, hot: usize, at: POINT) -> Option<Vec<Rect>> {
    if docked { return docked_bar(h, hot, at, win::taskbar_rect()?); } // sem a barra (Explorer reiniciando): mantém o último desenho
    wave(h, false);
    tip(h, ""); // solto: o cartão já mostra tudo
    let snap = snapshot();
    let (d, items) = card(&snap, hot, win::scale(h)).ok()?;
    widgets::place(h, &d, at, None);
    Some(items)
}
/// Barrinhas (estado e troca de player), anterior, tocar/pausar, próxima e um fio de progresso.
fn docked_bar(h: HWND, hot: usize, at: POINT, tb: RECT) -> Option<Vec<Rect>> {
    let mut snap = snapshot();
    // Some da barra só depois de 3 leituras seguidas sem player (~3 s): uma consulta que falha não pisca o widget.
    LAST.with_borrow_mut(|(empty, good)| if pick(&snap).is_some() { (*empty, *good) = (0, snap.clone()); } else { *empty += 1; if *empty < 3 { snap = good.clone(); } });
    let Some(pl) = pick(&snap) else {
        tip(h, "");
        wave(h, false);
        let (r, d) = (win::window_rect(h), canvas(1.0, 1.0).ok()?.finish().ok()?);
        win::present(h, &d, r.left, r.top, 255);
        return Some(vec![]);
    };
    let (name, many) = (app_name(&pl.app), snap.players.len() > 1);
    let mut text = format!("{}\n{}\n", title_of(pl), if pl.artist.is_empty() { name } else { format!("{} · {name}", pl.artist) });
    text += &if pl.duration > 0 { format!("{} / {}", time_text(pl.position), time_text(pl.duration)) } else { t("Ao vivo", "Live", "En vivo").into() };
    if many { text += t("\nClique nas barrinhas para trocar de player", "\nClick the bars to switch player", "\nHaz clic en las barras para cambiar de reproductor"); }
    tip(h, &text);
    let (th, b) = (app::theme(), Bar::new(&tb));
    let (s, ink, moving) = (b.s, |a| rgba(if b.dark { 0xFFFFFF } else { 0 }, a), animations());
    let off = ink(if b.dark { 0.32 } else { 0.3 });
    // A cor do tema; se ela sumir na barra (o Claro tem destaque quase preto), a do texto da barra.
    let lum = 0.2126 * th.accent.r + 0.7152 * th.accent.g + 0.0722 * th.accent.b;
    let hi = if if b.dark { lum < 0.28 } else { lum > 0.78 } { b.text } else { th.accent };
    let (bt, gap) = (30.0 * s, 2.0 * s);
    let cv = canvas(4.0 * bt + 3.0 * gap + 8.0 * s, bar_height(&tb)).ok()?;
    let (rt, w, ht) = (cv.rt.clone(), cv.w as f32, cv.h as f32);
    let p = Painter::new(&rt, &th, s).ok()?;
    b.back(&p, cv.w, cv.h, if hot > 0 { 0.06 } else { 0.0 });
    let (cy, mut x) = (ht / 2.0 - 1.5 * s, 4.0 * s);
    let mut items = vec![Rect::default(); 5];
    let who = rect(x, cy - bt / 2.0, x + bt, cy + bt / 2.0);
    items[WHO] = who;
    if hot == WHO + 1 && many { p.fill(who, 6.0 * s, ink(0.1)); }
    // Ondas suaves com velocidades diferentes, ~25 vezes por segundo. "Efeitos de animação" desligado no Windows: alturas fixas.
    let now = now_ms() / 1000.0;
    for (i, (speed, phase)) in [(5.1, 0.0), (7.3, 1.7), (6.2, 3.4)].into_iter().enumerate() {
        let k = if !pl.playing { 0.33 } else if moving { 0.25 + 0.75 * (0.5 + 0.5 * (now * speed + phase).sin() * (0.75 + 0.25 * (now * 1.3 + i as f64).sin())) } else { 0.25 + 0.75 * if i == 1 { 0.9 } else { 0.55 } };
        let bx = who.left + 9.0 * s + i as f32 * 5.0 * s;
        p.fill(rect(bx, cy + 6.0 * s - k as f32 * 12.0 * s, bx + 3.0 * s, cy + 6.0 * s), s, if pl.playing { hi } else { off });
    }
    if many { // número de players: clique troca
        let dot = rect(who.right - 11.0 * s, who.top + 2.0 * s, who.right - s, who.top + 12.0 * s);
        p.fill(dot, 5.0 * s, b.text);
        p.text(&snap.players.len().min(9).to_string(), rect(dot.left, dot.top - s, dot.right, dot.bottom), 8.0, if b.dark { rgb(0x111111) } else { rgb(0xFFFFFF) }, BOLD, CENTER);
    }
    for (i, (on, g)) in controls(pl).into_iter().enumerate() {
        x += bt + gap;
        items[i] = rect(x, cy - bt / 2.0, x + bt, cy + bt / 2.0);
        if on && hot == i + 1 { p.fill(items[i], 6.0 * s, ink(0.1)); }
        glyph(&p, g, x + bt / 2.0, cy, if i == PLAY { 14.0 } else { 12.0 } * s, if on { b.text } else { off });
    }
    thread_line(&p, rect(6.0 * s, ht - 4.0 * s, w - 6.0 * s, ht - 2.0 * s), s, ink(0.14), hi, pl.progress()); // ao vivo: cheio
    drop(p);
    let d = cv.finish().ok()?;
    widgets::place_docked(h, &d, at.x, &tb);
    wave(h, pl.playing && moving);
    Some(items)
}
fn animations() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), Default::default()); }
    on.as_bool()
}
/// Cartão flutuante: capa, player, título, artista, posição, controles e chips. Compacto: uma linha.
fn card(snap: &Snapshot, hot: usize, s: f32) -> Res<(vizu_core::dib::Dib, Vec<Rect>)> {
    let (th, pl) = (app::theme(), pick(snap));
    let compact = pl.is_some() && read_bool("MusicCompact", false);
    let chips = pl.is_some() && !compact && snap.players.len() > 1;
    let (c, m, w) = (Palette::of(&th), MARGIN * s, if compact { 320.0 } else { 300.0 } * s);
    let (hi, back) = (highlight(&th, &c), surface(&th));
    let h = if compact { 52.0 } else if pl.is_some() { 12.0 + 64.0 + 12.0 + 18.0 + 8.0 + 40.0 + if chips { 36.0 } else { 0.0 } + 12.0 } else { 76.0 } * s;
    let cv = canvas(w + 2.0 * m, h + 2.0 * m)?;
    let rt = cv.rt.clone();
    let p = Painter::new(&rt, &th, s)?;
    let (r, rad) = (rect(m, m, m + w, m + h), if compact { 12.0 } else { 14.0 } * s);
    p.shadow(r, rad);
    p.fill(r, rad, back);
    p.stroke(r, rad, c.line, s);
    let (x, xr, mut y) = (r.left + 12.0 * s, r.right - 12.0 * s, r.top + 12.0 * s);
    let mut items = vec![];
    if let Some(pl) = pl { items.resize(5, Rect::default()); if compact {
        let (cy, b) = ((r.top + r.bottom) / 2.0, 32.0 * s);
        cover(&p, pl, rect(x - 4.0 * s, cy - 18.0 * s, x + 32.0 * s, cy + 18.0 * s), 8.0 * s, c.panel, th.text2, 1.0);
        let bx = xr - 3.0 * b + 4.0 * s;
        for (i, (on, g)) in controls(pl).into_iter().enumerate() {
            let q = rect(bx + i as f32 * b, cy - b / 2.0, bx + (i + 1) as f32 * b, cy + b / 2.0);
            if on { items[i] = q; if hot == i + 1 { p.fill(q, b / 2.0, c.hover); } }
            glyph(&p, g, (q.left + q.right) / 2.0, cy, if i == PLAY { 15.0 } else { 12.0 } * s, if on { th.text } else { c.box_ });
        }
        let (tx, tr) = (x + 42.0 * s, bx - 6.0 * s);
        p.text(title_of(pl), rect(tx, cy - 17.0 * s, tr, cy + s), 13.0, th.text, SEMI_BOLD, LEFT);
        p.text(&if pl.artist.is_empty() { app_name(&pl.app) } else { pl.artist.clone() }, rect(tx, cy + s, tr, cy + 17.0 * s), 11.5, th.text2, NORMAL, LEFT);
        thread_line(&p, rect(r.left + 10.0 * s, r.bottom - 3.0 * s, r.right - 10.0 * s, r.bottom - 1.5 * s), s, c.track, if pl.playing { hi } else { c.used }, pl.progress());
    } else {
        cover(&p, pl, rect(x, y, x + 64.0 * s, y + 64.0 * s), 10.0 * s, c.panel, th.text2, 1.0);
        let tx = x + 76.0 * s;
        p.fill(rect(tx, y + 8.0 * s, tx + 6.0 * s, y + 14.0 * s), 3.0 * s, if pl.playing { hi } else { c.box_ });
        p.text(&app_name(&pl.app), rect(tx + 11.0 * s, y + 3.0 * s, xr, y + 19.0 * s), 11.0, th.text2, MEDIUM, LEFT);
        p.text(title_of(pl), rect(tx, y + 21.0 * s, xr, y + 41.0 * s), 14.0, th.text, SEMI_BOLD, LEFT);
        p.text(&pl.artist, rect(tx, y + 42.0 * s, xr, y + 60.0 * s), 12.5, th.text2, NORMAL, LEFT);
        y += 76.0 * s;
        let (seek, live, lw) = (pl.can.seek && pl.duration > 0, pl.duration == 0, 40.0 * s);
        p.text(&if live { t("AO VIVO", "LIVE", "EN VIVO").into() } else { time_text(pl.position) }, rect(x, y, x + lw, y + 18.0 * s), 11.0, th.text2, NORMAL, LEFT);
        if !live { p.text(&time_text(pl.duration), rect(xr - lw, y, xr, y + 18.0 * s), 11.0, th.text2, NORMAL, RIGHT); }
        let track = rect(x + lw + 4.0 * s, y + 7.0 * s, xr - lw - 4.0 * s, y + 11.0 * s);
        if seek { items[SEEK] = rect(track.left, y, track.right, y + 18.0 * s); }
        thread_line(&p, track, 2.0 * s, c.track, if seek { th.text } else { c.used }, pl.progress());
        if seek && hot == SEEK + 1 { let kx = track.left + (track.right - track.left) * pl.progress(); p.fill(rect(kx - 6.0 * s, y + 3.0 * s, kx + 6.0 * s, y + 15.0 * s), 6.0 * s, th.text); }
        y += 26.0 * s;
        let mid = (r.left + r.right) / 2.0;
        for (i, (on, g)) in controls(pl).into_iter().enumerate() {
            let (cx, cy, half) = (mid + (i as f32 - 1.0) * 58.0 * s, y + 20.0 * s, if i == PLAY { 22.0 } else { 18.0 } * s);
            let q = rect(cx - half, cy - half, cx + half, cy + half);
            if on { items[i] = q; }
            if i == PLAY { p.fill(q, half, if hot == PLAY + 1 { th.text2 } else { th.text }); } else if on && hot == i + 1 { p.fill(q, half, c.hover); }
            let col = if i == PLAY { Color { a: 1.0, ..back } } else if on { th.text } else { c.box_ };
            glyph(&p, g, cx, cy, if i == PLAY { 16.0 } else { 14.0 } * s, col);
        }
        y += 50.0 * s;
        let mut cx = x;
        for (i, q) in snap.players.iter().enumerate().take(if chips { 4 } else { 0 }) { // um chip por player
            let n = app_name(&q.app);
            let w = p.measure(&n, 11.5, NORMAL) + 30.0 * s;
            if cx + w > xr { break; }
            let (b, sel) = (rect(cx, y, cx + w, y + 24.0 * s), std::ptr::eq(q, pl));
            items.resize(CHIP + i + 1, Rect::default());
            items[CHIP + i] = b;
            p.fill(b, 12.0 * s, if sel || hot == CHIP + i + 1 { c.hover } else { c.panel });
            p.stroke(b, 12.0 * s, if sel { th.text2 } else { c.line }, s);
            p.fill(rect(b.left + 10.0 * s, b.top + 9.0 * s, b.left + 16.0 * s, b.top + 15.0 * s), 3.0 * s, if q.playing { hi } else { c.box_ });
            p.text(&n, rect(b.left + 21.0 * s, b.top + 4.0 * s, b.right - 4.0 * s, b.bottom - 3.0 * s), 11.5, if sel { th.text } else { th.text2 }, NORMAL, LEFT);
            cx += w + 6.0 * s;
        }
    } } else {
        p.text(t("Nada tocando", "Nothing playing", "Nada sonando"), rect(x, r.top + 16.0 * s, xr, r.top + 36.0 * s), 13.5, th.text, SEMI_BOLD, CENTER);
        p.text(t("Abra o Spotify, o YouTube ou outro player", "Open Spotify, YouTube or another player", "Abre Spotify, YouTube u otro reproductor"), rect(x, r.top + 38.0 * s, xr, r.top + 58.0 * s), 12.0, th.text2, NORMAL, CENTER);
    }
    drop(p);
    Ok((cv.finish()?, items))
}

pub fn hot_at(items: &[Rect], p: POINT) -> usize { items.iter().position(|r| hit(r, p)).map_or(0, |i| i + 1) }
/// Posição pedida num clique na barra: a fração dela, da duração.
pub fn seek_to(r: &Rect, x: i32, duration: i64) -> Cmd { Cmd::Seek((((x as f32 - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0) as f64 * duration as f64) as i64) }
/// Clique no widget. true = trocou de player: redesenhe já.
pub fn click(items: &[Rect], p: POINT) -> bool {
    let snap = snapshot();
    let (Some(pl), Some(i)) = (pick(&snap), hot_at(items, p).checked_sub(1)) else { return false };
    let choose = |i: usize| snap.players.get(i).map(|q| CHOSEN.set(q.app.clone())).is_some();
    match i {
        PREV => send(&pl.app, Cmd::Prev),
        NEXT => send(&pl.app, Cmd::Next),
        PLAY => send(&pl.app, pl.toggle_cmd()),
        SEEK => send(&pl.app, seek_to(&items[SEEK], p.x, pl.duration)),
        WHO if snap.players.len() > 1 => return choose((snap.players.iter().position(|q| std::ptr::eq(q, pl)).unwrap_or(0) + 1) % snap.players.len()),
        CHIP.. => return choose(i - CHIP),
        _ => {}
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    fn player(app: &str) -> Player { Player { app: app.into(), title: "Faixa".into(), playing: true, duration: 100, position: 25, ..Default::default() } }
    #[test]
    fn nomes_e_tempo() {
        vizu_core::i18n::set_override(Some(vizu_core::i18n::Lang::Pt));
        for (a, b) in [("Spotify.exe", "Spotify"), ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify"), ("MSEdge", "Edge"), ("chrome", "Chrome"), ("X!App", "Player"), ("", "Player"), (r"C:\a\vlc.exe", "vlc"), ("ãéíõúãéíõúãéíõúãéíõú", "ãéíõúãéíõúãéíõúãéí")] { assert_eq!(app_name(a), b); }
        assert_eq!((time_text(1_870_000_000), time_text(0)), ("3:07".into(), "0:00".into()));
        assert_eq!((seek_to(&rect(10.0, 0.0, 110.0, 9.0), 60, 1000), seek_to(&rect(10.0, 0.0, 110.0, 9.0), -5, 1000)), (Cmd::Seek(500), Cmd::Seek(0)));
        vizu_core::i18n::set_override(None);
    }
    #[test]
    fn cartao_e_escolha_do_player() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        let _com = vizu_core::win::Com::sta();
        let mut a = player("Spotify.exe");
        a.can = Commands { toggle: true, next: true, seek: true, ..Default::default() };
        a.cover = Some(std::sync::Arc::new(Cover { w: 2, h: 1, bgra: vec![255; 8] }));
        let snap = Snapshot { players: vec![a, player("MSEdge")], current: Some(1) };
        assert_eq!(pick(&snap).unwrap().app, "MSEdge");
        CHOSEN.set("Spotify.exe".into());
        assert_eq!(pick(&snap).unwrap().app, "Spotify.exe");
        let (_, items) = card(&snap, 0, 1.0).unwrap();
        assert_eq!(items.len(), CHIP + 2);
        assert!(items[PREV] == Rect::default() && items[PLAY] != Rect::default() && items[SEEK] != Rect::default());
        CHOSEN.set(String::new());
        assert!(card(&Snapshot::default(), 0, 1.5).unwrap().1.is_empty());
    }
}
