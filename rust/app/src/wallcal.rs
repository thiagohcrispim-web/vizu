//! Fonte: WallCal.inc.h (VizuWallCalendar). Dono: B.
// Calendário do mês no fundo: caixa de vidro (o papel de parede atrás dela desfocado, com a cor e a opacidade escolhidas).
// Fica logo acima da área de trabalho e abaixo do resto; arrasta para mover, os cantos mudam o tamanho na mesma proporção,
// as setas trocam de mês e o clique num dia abre a Agenda nele.
use crate::{agenda, app, rain, widgets::{draw::canvas, kit::{clipped, destroy, layered, on_monitor, push_opacity, track_leave}}, win::{self, HANDLED}};
use std::cell::{Cell, RefCell};
use vizu_core::{canvas::{wic, PBGRA32}, config::{cfg, update}, diag, dib::Dib, error::Res, i18n::{month_name, t}, ical, reg::write_dword, text::from_wide, ui::{kit::{accent_of, on_accent_of}, *}};
use windows::{core::{w, BOOL, HSTRING, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Gdi::*, Imaging::*},
    UI::{Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

const W: f32 = 320.0;
const H: f32 = 296.0;
/// Margem para a sombra; não acompanha o tamanho escolhido.
const M: f32 = 24.0;
/// Quanto o papel de parede é reduzido para o vidro.
const SHRINK: f32 = 12.0;
// Alvos do mouse: setas, "Hoje", CORNER + 0..3 (superior esquerdo, superior direito, inferior esquerdo, inferior direito) e DAY + dia.
const PREV: i32 = 1;
const NEXT: i32 = 2;
const TODAY: i32 = 3;
const CORNER: i32 = 10;
const DAY: i32 = 100;

/// Inicial do dia da semana, 0 = domingo.
pub fn week_letter(d: usize) -> char { t("DSTQQSS", "SMTWTFS", "DLMXJVS").as_bytes()[d] as char }

/// Canto sendo puxado: o oposto (em pixels da tela) fica parado.
#[derive(Clone, Copy)]
struct Pull { corner: i32, anchor: (f32, f32), diag: f32, scale: u32 }
#[derive(Clone, Default)]
struct Layout { card: Rect, buttons: Vec<(i32, Rect)>, dpi: f32 }
impl Layout {
    /// -1 = fora do cartão: a sombra não responde.
    fn hit(&self, p: POINT) -> i32 {
        let (x, y, c, g) = (p.x as f32, p.y as f32, &self.card, 14.0 * self.dpi);
        for k in 0..4 { // cantos, mesmo um pouco para fora
            let (cx, cy) = corner(c, k);
            if (x - cx).abs() <= g && (y - cy).abs() <= g { return CORNER + k; }
        }
        if !hit(c, p) { return -1; }
        self.buttons.iter().find(|b| hit(&b.1, p)).map_or(0, |b| b.0)
    }
}
fn corner(c: &Rect, k: i32) -> (f32, f32) { (if k % 2 == 1 { c.right } else { c.left }, if k / 2 == 1 { c.bottom } else { c.top }) }

/// Papel de parede do monitor, reduzido e desfocado (PBGRA).
struct Blur { path: String, mon: RECT, w: u32, h: u32, px: Vec<u8> }
#[derive(Default)]
struct Ui { month: i32, hot: i32, pull: Option<Pull>, lay: Layout, day: i64 }
thread_local! {
    static WND: Cell<HWND> = Cell::new(HWND::default());
    static ST: RefCell<Ui> = RefCell::default();
    static BLUR: RefCell<Option<Blur>> = const { RefCell::new(None) };
}
fn window() -> Option<HWND> { Some(WND.get()).filter(|h| !h.is_invalid()) }
fn st<R>(f: impl FnOnce(&mut Ui) -> R) -> R { ST.with_borrow_mut(f) }
fn dpi_of(m: HMONITOR) -> f32 { let (mut x, mut y) = (96, 96); unsafe { let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y); } x as f32 / 96.0 }
/// Dia 1 do mês atual + `off`.
fn first_day(today: i64, off: i32) -> i64 { let (y, m, _) = ical::from_civil(today); let n = y * 12 + m - 1 + off; ical::civil(n.div_euclid(12), n.rem_euclid(12) + 1, 1) }

/// Três passadas de caixa (5 × 5): quase gaussiano.
fn soften(px: &mut Vec<u8>, w: usize, h: usize) {
    let mut out = vec![0u8; px.len()];
    for _ in 0..3 { for (n, step, along_x) in [(w, 1, true), (h, w, false)] {
        for (i, o) in out.iter_mut().enumerate() {
            let at = if along_x { i / 4 % w } else { i / 4 / w };
            let (a, b) = (at.saturating_sub(2), (at + 2).min(n - 1));
            let sum: u32 = (a..=b).map(|k| px[i + k * step * 4 - at * step * 4] as u32).sum();
            *o = (sum / (b - a + 1) as u32) as u8;
        }
        std::mem::swap(px, &mut out);
    } }
}
/// "Preenchendo" como o Windows: corta o que sobra, centralizado.
fn read_wallpaper(path: &str, mw: u32, mh: u32, w: u32, h: u32) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let wic = wic()?;
        let fr = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut iw, mut ih) = (0, 0);
        fr.GetSize(&mut iw, &mut ih)?;
        if iw == 0 || ih == 0 { return Err(E_INVALIDARG.into()); }
        let k = (mw as f64 / iw as f64).max(mh as f64 / ih as f64);
        let (cw, ch) = (iw.min((mw as f64 / k + 0.5) as u32).max(1), ih.min((mh as f64 / k + 0.5) as u32).max(1));
        let clip = wic.CreateBitmapClipper()?;
        clip.Initialize(&fr, &WICRect { X: ((iw - cw) / 2) as i32, Y: ((ih - ch) / 2) as i32, Width: cw as i32, Height: ch as i32 })?;
        let sc = wic.CreateBitmapScaler()?;
        sc.Initialize(&clip, w, h, WICBitmapInterpolationModeFant)?;
        let cv = wic.CreateFormatConverter()?;
        cv.Initialize(&sc, &PBGRA32, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = vec![0u8; w as usize * h as usize * 4];
        cv.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
        Ok(px)
    }
}
fn load_blur(mon: RECT) {
    let mut b = [0u16; MAX_PATH as usize];
    unsafe { let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, MAX_PATH, Some(b.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    let path = from_wide(&b);
    if BLUR.with_borrow(|b| b.as_ref().is_some_and(|b| b.path == path && b.mon == mon && !b.px.is_empty())) { return; }
    let (mw, mh) = ((mon.right - mon.left).max(1) as u32, (mon.bottom - mon.top).max(1) as u32);
    let (w, h) = ((mw as f32 / SHRINK).max(1.0) as u32, (mh as f32 / SHRINK).max(1.0) as u32);
    let mut px = if path.is_empty() { vec![] } else { read_wallpaper(&path, mw, mh, w, h).unwrap_or_default() }; // sem imagem: só a cor da caixa
    if !px.is_empty() { soften(&mut px, w as usize, h as usize); }
    BLUR.set(Some(Blur { path, mon, w, h, px }));
}
/// O pedaço do papel de parede atrás do cartão, que começa em `at` (pixels do monitor).
fn draw_blur(rt: &ID2D1RenderTarget, card: &Rect, at: (f32, f32)) {
    BLUR.with_borrow(|b| {
        let Some(b) = b.as_ref().filter(|b| !b.px.is_empty()) else { return };
        let pr = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        let (x, y, w, h) = (at.0 / SHRINK, at.1 / SHRINK, (card.right - card.left) / SHRINK, (card.bottom - card.top) / SHRINK);
        unsafe {
            if let Ok(bmp) = rt.CreateBitmap(D2D_SIZE_U { width: b.w, height: b.h }, Some(b.px.as_ptr() as _), b.w * 4, &pr) {
                rt.DrawBitmap(&bmp, Some(card), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&rect(x, y, x + w, y + h)));
            }
        }
    });
}
/// Sombra só por fora: por dentro ela escureceria o vidro e a opacidade baixa não ficaria transparente.
fn outer_shadow(p: &Painter, card: Rect, r: f32, size: (f32, f32)) -> windows::core::Result<()> {
    unsafe {
        let all = p.fac.CreateRectangleGeometry(&rect(0.0, 0.0, size.0, size.1))?;
        let inside = p.fac.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: card, radiusX: r, radiusY: r })?;
        let out = p.fac.CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, &[Some(all.into()), Some(inside.into())])?; // um dentro do outro: sobra só a volta
        clipped(&p.rt, &out.into(), || p.shadow(card, r));
    }
    Ok(())
}

/// `at`: canto do cartão no monitor.
struct View { today: i64, month: i32, hot: i32, dpi: f32, at: (f32, f32), mon: RECT }
fn draw(v: &View) -> Res<(Dib, Layout)> {
    let c = cfg();
    let s = v.dpi * c.cal_scale as f32 / 100.0;
    let m = M * v.dpi;
    let card = rect(m, m, m + W * s, m + H * s);
    let size = (card.right + m, card.bottom + m);
    let cv = canvas(size.0, size.1)?;
    let th = app::theme();
    let p = Painter::new(&cv.rt, &th, s)?;
    let (r, white, ink) = (16.0 * s, |a| rgba(0xFFFFFF, a), |a| rgba(c.cal_num, a));
    // De 20% a 0% vidro, sombra e filetes somem; em 0% ficam só os números.
    let k = (c.cal_opacity as f32 / 20.0).min(1.0);
    if k <= 0.0 { p.fill(card, r, rgba(0, 1.5 / 255.0)); } // invisível, mas ainda recebe o clique para arrastar
    else {
        push_opacity(&cv.rt, k);
        let shadow = outer_shadow(&p, card, r, size);
        // Com a chuva ligada, atrás do calendário está ela, não o arquivo do papel de parede: o vidro vira um véu da cor escolhida.
        let over_rain = c.rain_enabled && rain::running();
        if !over_rain { load_blur(v.mon); }
        let g = unsafe { p.fac.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: card, radiusX: r, radiusY: r }) };
        if let Ok(g) = &g {
            clipped(&cv.rt, &g.clone().into(), || {
                if !over_rain { draw_blur(&cv.rt, &card, v.at); }
                p.fill(card, 0.0, rgba(c.cal_box, (c.cal_opacity as f32 / 100.0 / k).min(1.0))); // a camada já multiplica por k
                let glow = [(0.0, white(0.16)), (1.0, white(0.0))];
                let sheen = [(0.0, white(0.10)), (0.45, white(0.02)), (1.0, white(0.0))]; // sem escurecer: a cor escolhida fica fiel
                for (area, deg, stops) in [(card, 160.0, &sheen[..]), (rect(card.left, card.top, card.right, card.top + 26.0 * s), 180.0, &glow[..]), (rect(card.right - 26.0 * s, card.top, card.right, card.bottom), 270.0, &glow[..])] {
                    if let Some(b) = p.gradient(&area, deg, stops) { p.fill_brush(&area, 0.0, &b); }
                }
            });
        }
        unsafe { cv.rt.PopLayer(); }
        shadow?;
        g?;
        p.fill(rect(card.left + r, card.top, card.right - r, card.top + s), 0.0, white(0.35 * k));
        p.fill(rect(card.right - s, card.top + r, card.right, card.bottom - r), 0.0, white(0.22 * k));
        p.stroke(card, r, white(0.12 * k), s);
    }

    let first = first_day(v.today, v.month);
    let (y, mo, _) = ical::from_civil(first);
    let (x0, y0) = (card.left + 20.0 * s, card.top + 20.0 * s);
    let name = month_name(mo as u32);
    let title = format!("{}{} {y}", name.chars().next().into_iter().flat_map(char::to_uppercase).collect::<String>(), name.chars().skip(1).collect::<String>());
    p.text(&title, rect(x0, y0, x0 + 170.0 * s, y0 + 24.0 * s), 18.0, ink(1.0), MEDIUM, LEFT);
    let (bs, by) = (28.0 * s, y0 - 2.0 * s);
    let next = card.right - 20.0 * s - bs;
    let prev = next - bs - 4.0 * s;
    let mut buttons = vec![];
    for (id, x, d) in [(PREV, prev, "m15 18-6-6 6-6"), (NEXT, next, "m9 18 6-6-6-6")] {
        let b = rect(x, by, x + bs, by + bs);
        p.fill(b, bs / 2.0, white(if v.hot == id { 0.16 } else { 0.06 }));
        p.feather(d, b, 14.0 * s, ink(0.8), 2.0);
        buttons.push((id, b));
    }
    if v.month != 0 { // "Hoje" só aparece fora do mês atual
        let x = prev - 8.0 * s;
        let b = rect(x - 52.0 * s, by, x, by + bs);
        p.fill(b, bs / 2.0, white(if v.hot == TODAY { 0.16 } else { 0.08 }));
        p.stroke(b, bs / 2.0, white(0.18), s);
        p.text(t("Hoje", "Today", "Hoy"), b, 12.0, ink(0.85), MEDIUM, CENTER);
        buttons.push((TODAY, b));
    }

    // Grade: domingo primeiro, fim de semana mais apagado, hoje na cor de destaque.
    let (cw, ch, gy) = (40.0 * s, 32.0 * s, y0 + 40.0 * s);
    for d in 0..7 {
        let x = x0 + d as f32 * cw;
        p.text(&week_letter(d).to_string(), rect(x, gy, x + cw, gy + 18.0 * s), 11.0, ink(if d % 6 == 0 { 0.32 } else { 0.45 }), MEDIUM, CENTER);
    }
    let n = ical::days_in(y, mo) as i64;
    let mut marks = [false; 32];
    for a in agenda::all(first, n) { if let Some(m) = usize::try_from(a.day() - first).ok().and_then(|i| marks.get_mut(i)) { *m = true; } }
    for i in 0..n {
        let day = i as i32 + 1;
        let cell = i as usize + agenda::dow(first);
        let (col, row, dd) = (cell % 7, cell / 7, 28.0 * s);
        let (cx, cy) = (x0 + (col as f32 + 0.5) * cw, gy + 24.0 * s + (row as f32 + 0.5) * ch);
        let b = rect(cx - dd / 2.0, cy - dd / 2.0, cx + dd / 2.0, cy + dd / 2.0);
        buttons.push((DAY + day, b));
        let (now, over) = (first + i == v.today, v.hot == DAY + day);
        if now { p.fill(b, dd / 2.0, accent_of(&th)); } else if over { p.fill(b, dd / 2.0, white(1.0)); }
        let col = if now { on_accent_of(&th) } else if over { rgb(0) } else { ink(if col % 6 == 0 { 0.5 } else { 0.82 }) };
        p.text(&day.to_string(), b, 13.0, col, if now || over { SEMI_BOLD } else { NORMAL }, CENTER);
        if marks[i as usize] && !now && !over { p.fill(rect(cx - 2.0 * s, b.bottom - s, cx + 2.0 * s, b.bottom + 3.0 * s), 2.0 * s, ink(0.45)); }
    }
    if (CORNER..CORNER + 4).contains(&v.hot) { // marca de redimensionar
        let q = v.hot - CORNER;
        let (cx, cy) = corner(&card, q);
        let (ex, ey) = (cx + if q % 2 == 1 { -14.0 } else { 14.0 } * s, cy + if q / 2 == 1 { -14.0 } else { 14.0 } * s);
        p.fill(rect(cx.min(ex), cy - s, cx.max(ex), cy + s), s, white(0.9));
        p.fill(rect(cx - s, cy.min(ey), cx + s, cy.max(ey)), s, white(0.9));
    }
    drop(p);
    Ok((cv.finish()?, Layout { card, buttons, dpi: v.dpi }))
}

pub fn render() {
    let Some(h) = window() else { return };
    let wr = win::window_rect(h);
    let hm = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY) };
    let (mon, dpi) = (win::monitor_info(hm).rcMonitor, dpi_of(hm));
    let at = ((wr.left - mon.left) as f32 + M * dpi, (wr.top - mon.top) as f32 + M * dpi);
    let v = st(|u| View { today: agenda::today(), month: u.month, hot: u.hot, dpi, at, mon });
    if let Ok((d, lay)) = draw(&v).inspect_err(|e| diag::note("calendário no fundo", "desenho", e.hresult(), "")) {
        st(|u| u.lay = lay);
        win::present(h, &d, wr.left, wr.top, 255);
    }
}

/// Canto superior esquerdo do cartão. Sem posição gravada (ou fora das telas): alto à direita da área de trabalho.
fn card_pos() -> POINT {
    let c = cfg();
    if c.cal_x != i32::MIN && c.cal_y != i32::MIN && on_monitor(c.cal_x.saturating_add(20), c.cal_y.saturating_add(20)) { return POINT { x: c.cal_x, y: c.cal_y }; }
    let m = win::primary_monitor();
    let (wa, s) = (win::monitor_info(m).rcWork, dpi_of(m));
    POINT { x: wa.right - (48.0 * s) as i32 - (W * s * c.cal_scale as f32 / 100.0) as i32, y: wa.top + (48.0 * s) as i32 }
}
/// Põe a janela com o cartão em (x, y), no tamanho escolhido.
fn move_card(h: HWND, x: f32, y: f32, dpi: f32) {
    let (k, m) = (dpi * cfg().cal_scale as f32 / 100.0, M * dpi);
    unsafe { let _ = SetWindowPos(h, Some(HWND_BOTTOM), (x - m) as i32, (y - m) as i32, (W * k + 2.0 * m) as i32, (H * k + 2.0 * m) as i32, SWP_NOACTIVATE); }
    render();
}
/// Volta para a posição gravada (WallCalPlace).
pub fn place() {
    let Some(h) = window() else { return };
    let c = card_pos();
    move_card(h, c.x as f32, c.y as f32, dpi_of(unsafe { MonitorFromPoint(c, MONITOR_DEFAULTTOPRIMARY) }));
}
fn save_pos(h: HWND) {
    let (wr, m) = (win::window_rect(h), st(|u| (M * u.lay.dpi) as i32));
    update(|c| (c.cal_x, c.cal_y) = (wr.left + m, wr.top + m));
    let c = cfg();
    for (n, v) in [("WallCalX", c.cal_x as u32), ("WallCalY", c.cal_y as u32), ("WallCalScale", c.cal_scale)] { write_dword(n, v); }
}

unsafe extern "system" fn icons_host(h: HWND, out: LPARAM) -> BOOL {
    if FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_ok_and(|v| !v.is_invalid()) { *(out.0 as *mut HWND) = h; return FALSE; }
    TRUE
}
/// Depois de qual janela o calendário fica na pilha: a que está logo acima da área de trabalho (a dos ícones). HWND_BOTTOM
/// o punha ABAIXO dela, e ele sumia ao clicar no fundo.
fn above_desktop() -> HWND {
    unsafe {
        let mut host = HWND::default();
        let _ = EnumWindows(Some(icons_host), LPARAM(&mut host as *mut _ as isize)); // "erro" = parou porque achou
        if host.is_invalid() { host = win::find(w!("Progman")).unwrap_or_default(); }
        if host.is_invalid() { return HWND_BOTTOM; }
        GetWindow(host, GW_HWNDPREV).ok().filter(|p| !p.is_invalid()).unwrap_or(HWND_TOP) // nada acima dela: topo
    }
}
fn restack(h: HWND) {
    let after = above_desktop();
    if after != h { unsafe { let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
}

/// Tamanho proporcional: segue a distância do mouse ao canto parado.
fn pull_to(h: HWND, q: Pull, at: POINT) {
    let d = (at.x as f32 - q.anchor.0).hypot(at.y as f32 - q.anchor.1);
    let sc = (q.scale as f32 * d / q.diag.max(1.0)).clamp(60.0, 250.0) as u32;
    if sc == cfg().cal_scale { return; }
    update(|c| c.cal_scale = sc);
    let dpi = dpi_of(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY) });
    let k = dpi * sc as f32 / 100.0;
    move_card(h, q.anchor.0 - if q.corner % 2 == 1 { 0.0 } else { W * k }, q.anchor.1 - if q.corner / 2 == 1 { 0.0 } else { H * k }, dpi);
}
fn click(h: HWND, p: POINT) {
    let (id, lay) = st(|u| (u.lay.hit(p), u.lay.card));
    match id {
        PREV => { st(|u| u.month -= 1); render(); }
        NEXT => { st(|u| u.month += 1); render(); }
        TODAY => { st(|u| u.month = 0); render(); }
        _ if (CORNER..CORNER + 4).contains(&id) => {
            let (corner, wr) = (id - CORNER, win::window_rect(h));
            let m = lay.left as i32 as f32;
            let anchor = (if corner % 2 == 1 { wr.left as f32 + m } else { wr.right as f32 - m }, if corner / 2 == 1 { wr.top as f32 + m } else { wr.bottom as f32 - m });
            st(|u| u.pull = Some(Pull { corner, anchor, diag: (lay.right - lay.left).hypot(lay.bottom - lay.top), scale: cfg().cal_scale }));
            unsafe { SetCapture(h); }
        }
        _ if id > DAY => app::show(agenda::open_at(first_day(agenda::today(), st(|u| u.month)) + (id - DAY - 1) as i64)),
        _ => {
            unsafe { let _ = ReleaseCapture(); SendMessageW(h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), None); } // arrasta até soltar
            save_pos(h);
        }
    }
}

struct Calendar;
impl win::Window for Calendar {
    const CLASS: PCWSTR = w!("VizuWallCalendar");
    const ARROW: bool = true;
    fn message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_NCHITTEST => { // o clique na sombra passa para a área de trabalho
                let mut p = win::point(lp);
                unsafe { let _ = ScreenToClient(h, &mut p); }
                Some(LRESULT(if st(|u| u.lay.hit(p)) < 0 { HTTRANSPARENT as isize } else { HTCLIENT as isize }))
            }
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_WINDOWPOSCHANGING => {
                let after = above_desktop();
                let wp = unsafe { &mut *(lp.0 as *mut WINDOWPOS) };
                if after == h { wp.flags |= SWP_NOZORDER; } else { wp.hwndInsertAfter = after; wp.flags &= !SWP_NOZORDER; }
                HANDLED
            }
            WM_MOUSEMOVE => {
                let mut p = win::point(lp);
                if let Some(q) = st(|u| u.pull) { unsafe { let _ = ClientToScreen(h, &mut p); } pull_to(h, q, p); return HANDLED; }
                if st(|u| { let id = u.lay.hit(p); std::mem::replace(&mut u.hot, id) != id }) { render(); }
                track_leave(h);
                HANDLED
            }
            WM_MOUSELEAVE => { if st(|u| u.pull.is_none() && std::mem::take(&mut u.hot) != 0) { render(); } HANDLED }
            WM_SETCURSOR => {
                win::set_cursor(match st(|u| u.pull.map_or(u.hot, |q| CORNER + q.corner)) { 10 | 13 => IDC_SIZENWSE, 11 | 12 => IDC_SIZENESW, 1.. => IDC_HAND, _ => IDC_SIZEALL });
                Some(LRESULT(1))
            }
            WM_LBUTTONDOWN => { click(h, win::point(lp)); HANDLED }
            // Soltar o mouse tira a captura e WM_CAPTURECHANGED grava; o mesmo vale se outra janela a tomar.
            WM_LBUTTONUP => { if st(|u| u.pull.is_some()) { unsafe { let _ = ReleaseCapture(); } } HANDLED }
            WM_CAPTURECHANGED => { if st(|u| u.pull.take().is_some()) { save_pos(h); render(); } HANDLED }
            WM_TIMER if wp.0 == 2 => { // "Mostrar área de trabalho" e cliques no fundo mexem na pilha
                if !win::visible(h) { unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); } }
                restack(h);
                HANDLED
            }
            WM_TIMER => { // virada do dia e eventos novos da Agenda
                let today = agenda::today();
                st(|u| if std::mem::replace(&mut u.day, today) != today { u.month = 0; });
                render();
                HANDLED
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => { BLUR.set(None); place(); HANDLED }
            WM_DESTROY => { if window() == Some(h) { WND.set(HWND::default()); } BLUR.set(None); HANDLED }
            _ => None,
        }
    }
}

pub fn enable(on: bool) {
    match (on, window()) {
        (false, Some(h)) => destroy(h),
        (true, None) => {
            st(|u| *u = Ui { day: agenda::today(), ..Default::default() });
            // Sem dono e sem botão na barra; WS_EX_NOACTIVATE: o clique não rouba o foco da janela em uso.
            let h = match layered::<Calendar>(WINDOW_EX_STYLE(0), "Vizu") { Ok(h) => h, Err(e) => return diag::note("calendário no fundo", "CreateWindow", e.hresult(), "") };
            WND.set(h);
            place();
            unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
            restack(h);
            win::timer(h, 1, 60000);
            win::timer(h, 2, 1000);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view(month: i32, hot: i32) -> View { View { today: ical::civil(2026, 1, 15), month, hot, dpi: 1.0, at: (100.0, 50.0), mon: RECT { left: 0, top: 0, right: 1280, bottom: 720 } } }
    #[test]
    fn meses() {
        let d = ical::civil(2026, 1, 15);
        assert_eq!([-13, -1, 0, 11, 12].map(|o| ical::from_civil(first_day(d, o))), [(2024, 12, 1), (2025, 12, 1), (2026, 1, 1), (2026, 12, 1), (2027, 1, 1)]);
    }
    #[test]
    fn desfoque() {
        let mut px = vec![200u8; 9 * 7 * 4];
        soften(&mut px, 9, 7);
        assert!(px.iter().all(|v| *v == 200)); // cor lisa continua igual, inclusive nas bordas
        px[(3 * 9 + 4) * 4] = 0;
        soften(&mut px, 9, 7);
        assert!(px[(3 * 9 + 4) * 4] > 150 && px[(3 * 9 + 3) * 4] < 200 && px[(3 * 9 + 4) * 4 + 1] == 200);
        for (w, h) in [(1, 1), (1, 9), (9, 1), (2, 3)] { let mut px = vec![7u8; w * h * 4]; soften(&mut px, w, h); assert!(px.iter().all(|v| *v == 7)); }
    }
    #[test]
    fn desenha_e_acha_o_clique() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        let _com = vizu_core::win::Com::sta();
        let (d, lay) = draw(&view(0, 0)).unwrap();
        assert_eq!((d.w, d.ht), (368, 344));
        let at = |x, y| lay.hit(POINT { x, y });
        assert_eq!((at(2, 100), at(24, 24), at(343, 24), at(24, 319), at(200, 300)), (-1, 10, 11, 12, 0));
        assert_eq!(lay.buttons.len(), 2 + 31); // sem "Hoje" no mês atual
        for (id, b) in &lay.buttons { assert_eq!(at(((b.left + b.right) / 2.0) as i32, ((b.top + b.bottom) / 2.0) as i32), *id); }
        let (_, feb) = draw(&view(1, 12)).unwrap();
        assert_eq!(feb.buttons.len(), 3 + 28);
        update(|c| c.cal_opacity = 0);
        let (d, _) = draw(&view(0, 0)).unwrap();
        let px = |x: usize, y: usize| d.pixels()[(y * 368 + x) * 4 + 3];
        assert!(px(180, 310) > 0 && px(10, 10) == 0, "o cartão invisível ainda precisa receber o clique");
        update(|c| c.cal_opacity = 40);
    }
}
