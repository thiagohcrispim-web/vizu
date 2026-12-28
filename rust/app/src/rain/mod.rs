//! Fonte: Rain.inc.h (WallEngine: chuva digital, WallClock em `clock.rs` e The_Eye em `eye.rs`). Dono: D.
//! A janela fica na camada do papel de parede, atrás dos ícones, e redesenha o papel de parede por baixo de tudo.
mod clock;
mod eye;
use crate::win::{self, Place, Window};
use std::cell::{Cell, RefCell};
use vizu_core::{canvas, diag, diag_hr, fonts, text::{hp, path_from_wide}, ui::{d2d, rect, target_props, Rect}, win::now_ms};
use windows::{core::{w, Result, BOOL, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, DirectWrite::*, Dwm::*, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, Gdi::*, Imaging::*},
    System::Power::*, UI::WindowsAndMessaging::*}};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub enabled: bool, pub color: u32, pub opacity: f32, pub cycle_ms: u32, pub head_ratio: f32,
    /// 0 Katakana espelhado, 1 Latin, 2 custom_chars.
    pub charset: u32,
    pub fps: u32, pub custom_chars: String,
    // WallClock: relógio gigante por baixo da chuva
    pub clock: bool, pub clock_colors: [u32; 3], pub clock_count: u32, pub clock_opacity: f32,
    /// % da largura do monitor principal.
    pub clock_size: u32,
    pub clock_glass: bool, pub clock_font: String, pub clock_weight: u32, pub clock_italic: bool,
    // The_Eye: olho que segue o cursor
    pub eye: bool, pub eye_coarse: bool, pub eye_size: u32,
}

/// Números determinísticos (xorshift32): a mesma tela dá sempre a mesma chuva.
struct Rand(u32);
impl Rand {
    fn next(&mut self) -> u32 { self.0 = scramble(self.0); self.0 }
    fn unit(&mut self) -> f32 { (self.next() % 10000) as f32 / 10000.0 }
}
fn scramble(mut s: u32) -> u32 { s ^= s << 13; s ^= s >> 17; s ^= s << 5; s }

fn charset(c: &Config) -> Vec<u16> {
    let custom: Vec<u16> = c.custom_chars.encode_utf16().collect();
    match c.charset {
        1 => (b'0'..=b'9').chain(b'A'..=b'Z').chain(b'a'..=b'z').map(u16::from).collect(),
        2 if !custom.is_empty() => custom,
        _ => (0x30A0..=0x30FF).collect(), // Katakana
    }
}
/// Uma coluna da chuva: velocidade, posição inicial e comprimento em linhas.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Column { speed: f32, offset: f32, len: u32 }
fn columns(n: u32, rows: u32, r: &mut Rand) -> Vec<Column> {
    (0..n).map(|_| Column { speed: 0.5 + (r.next() % 1000) as f32 / 2000.0, offset: (r.next() % (rows + 1)) as f32, len: 5 + r.next() % (rows / 3).max(1) }).collect()
}
/// Opacidade do caractere `i` contado a partir da cabeça; true = cabeça.
fn drop_alpha(i: u32, len: u32, head_ratio: f32, opacity: f32) -> (f32, bool) {
    let head = i < ((len as f32 * head_ratio) as u32).max(1);
    (if head { (opacity * 3.0).min(1.0) } else { (1.0 - i as f32 / len as f32) * opacity }, head)
}
fn glyph(col: u32, row: u32, frame: u32, n: usize) -> usize {
    scramble(col.wrapping_mul(73856093) ^ row.wrapping_mul(19349663) ^ (frame / 6).wrapping_mul(83492791)) as usize % n
}
/// "Preencher": a imagem cobre o monitor sem deformar, centralizada.
fn cover(m: &Rect, w: f32, h: f32) -> Rect {
    let (mw, mh) = (m.right - m.left, m.bottom - m.top);
    let k = (mw / w).max(mh / h);
    let (x, y) = (m.left + (mw - w * k) / 2.0, m.top + (mh - h * k) / 2.0);
    rect(x, y, x + w * k, y + h * k)
}

/// Bitmaps do papel de parede e do olho: valem só para o alvo em que foram criados.
#[derive(Default)]
struct Wall { image: Option<ID2D1Bitmap>, /** 1/16 do tamanho, desfocado (vidro do WallClock). */ blur: Option<ID2D1Bitmap>, eye: Option<ID2D1Bitmap> }
struct Layer {
    wnd: HWND, progman: bool,
    /// Canto da área de trabalho virtual: origem da janela em coordenadas da tela.
    origin: POINT,
    rt: Option<ID2D1HwndRenderTarget>, wall: Wall,
    font: IDWriteTextFormat, chars: Vec<u16>, cols: Vec<Column>, rows: u32, cw: f32, ch: f32,
    t0: f64, frames: u64, clock: clock::Clock, eye: eye::Eye,
}
thread_local! {
    static CFG: RefCell<Config> = RefCell::default();
    static LAYER: RefCell<Option<Layer>> = const { RefCell::new(None) };
    static PAUSED: Cell<&'static str> = const { Cell::new("") };
}

// ---------- onde a janela fica ----------

/// Camada do papel de parede (atrás dos ícones); true: logo abaixo da janela dos ícones, devolvida junto.
/// - Windows 11 24H2 em diante: o Progman tem como filhas SHELLDLL_DefView (ícones) e WorkerW (papel de parede). A chuva vira filha do Progman.
/// - Até o 23H2: a WorkerW de nível superior com SHELLDLL_DefView guarda os ícones, e a WorkerW seguinte é a do papel de parede. A chuva vira filha dela.
fn wallpaper_parent() -> Option<(HWND, Option<HWND>)> {
    let icons = w!("SHELLDLL_DefView");
    let find = |parent: Option<HWND>, after: Option<HWND>, class: PCWSTR| unsafe { FindWindowExW(parent, after, class, None) }.ok().filter(|h| !h.is_invalid());
    let progman = win::find(w!("Progman"))?;
    // pede ao Explorer para criar a WorkerW (mensagem não documentada usada por papéis de parede animados)
    for (a, b) in [(0xD, 1), (0, 0)] { unsafe { SendMessageTimeoutW(progman, 0x052C, WPARAM(a), LPARAM(b), SMTO_NORMAL, 1000, None); } }
    let view = find(Some(progman), None, icons);
    if view.is_some() && find(Some(progman), None, w!("WorkerW")).is_some() { return Some((progman, view)); }
    let mut worker = find(None, None, w!("WorkerW"));
    while let Some(h) = worker {
        if find(Some(h), None, icons).is_some() { if let Some(wall) = find(None, Some(h), w!("WorkerW")) { return Some((wall, None)); } break; }
        worker = find(None, Some(h), w!("WorkerW"));
    }
    view.map(|v| (progman, Some(v))) // sem WorkerW: desenha no Progman, abaixo dos ícones
}

// ---------- quando pausar ----------

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL { (*(out.0 as *mut Vec<HMONITOR>)).push(m); true.into() }
    let mut v: Vec<HMONITOR> = vec![];
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize)); }
    v
}
/// Alguma janela comum cobre a área útil do monitor (maximizada ou tela cheia)?
fn covered(m: HMONITOR) -> bool {
    struct Look { work: RECT, covered: bool }
    unsafe extern "system" fn each(h: HWND, look: LPARAM) -> BOOL {
        let look = &mut *(look.0 as *mut Look);
        if !win::visible(h) || IsIconic(h).as_bool() { return true.into(); }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        let skip = (WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE).0; // relógio, widgets, sobreposições
        if cloaked != 0 || GetWindowLongW(h, GWL_EXSTYLE) as u32 & skip != 0 || ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&win::class_of(h).as_str()) { return true.into(); }
        let (r, w) = (win::window_rect(h), &look.work);
        look.covered = r.left <= w.left + 8 && r.top <= w.top + 8 && r.right >= w.right - 8 && r.bottom >= w.bottom - 8;
        (!look.covered).into()
    }
    let mut look = Look { work: win::monitor_info(m).rcWork, covered: false };
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut look as *mut _ as isize)); }
    look.covered
}
/// Só pausa quando não dá para ver: TODOS os monitores cobertos, tela bloqueada, ou bateria fraca. (Na 19.5.9 uma janela
/// maximizada em QUALQUER monitor, ou "Mostrar animações" desligado no Windows, congelava a chuva inteira.)
fn paused() -> bool {
    let mut ps = SYSTEM_POWER_STATUS::default();
    let why = if unsafe { GetForegroundWindow() }.is_invalid() { "tela bloqueada" }
        else if unsafe { GetSystemPowerStatus(&mut ps) }.is_ok() && ps.ACLineStatus == 0 && ps.BatteryFlag & (2 | 4) != 0 { "bateria fraca" }
        else if monitors().into_iter().all(covered) { "todos os monitores cobertos por janelas" } else { "" };
    if PAUSED.replace(why) != why { diag::log(&if why.is_empty() { "chuva: andando".into() } else { format!("chuva: pausada ({why})") }); }
    !why.is_empty()
}

// ---------- desenho ----------

fn load_wallpaper(rt: &ID2D1RenderTarget) -> Option<ID2D1Bitmap> {
    unsafe {
        let mut b = [0u16; 1024];
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, b.len() as u32, Some(b.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        let path = path_from_wide(&b);
        if path.as_os_str().is_empty() { return None; }
        let load = || -> Result<ID2D1Bitmap> {
            let wic = canvas::wic()?;
            let dec = wic.CreateDecoderFromFilename(&hp(&path), None, GENERIC_READ, WICDecodeMetadataCacheOnLoad)?;
            let cv = wic.CreateFormatConverter()?;
            cv.Initialize(&dec.GetFrame(0)?, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut)?;
            rt.CreateBitmapFromWicBitmap(&cv, None)
        };
        load().ok()
    }
}
impl Layer {
    /// Um monitor em coordenadas da janela.
    fn local(&self, m: &RECT) -> Rect { let (x, y) = (self.origin.x, self.origin.y); rect((m.left - x) as f32, (m.top - y) as f32, (m.right - x) as f32, (m.bottom - y) as f32) }
    fn target(&mut self) -> Option<ID2D1RenderTarget> {
        if self.rt.is_none() {
            let mut rc = RECT::default();
            let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, ..target_props(D2D1_RENDER_TARGET_TYPE_DEFAULT) };
            unsafe {
                let _ = GetClientRect(self.wnd, &mut rc);
                let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.wnd, pixelSize: D2D_SIZE_U { width: rc.right as u32, height: rc.bottom as u32 }, ..Default::default() };
                let rt = d2d().and_then(|f| f.CreateHwndRenderTarget(&props, &hp)).ok()?;
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.wall = Wall { image: load_wallpaper(&rt), ..Default::default() };
                self.rt = Some(rt);
            }
        }
        self.rt.clone().map(Into::into)
    }
    fn forget_target(&mut self) { self.rt = None; self.wall = Wall::default(); }
    /// Um quadro: papel de parede em cada monitor, olho, relógio e a chuva por cima.
    fn draw(&mut self, c: &Config) {
        let Some(rt) = self.target() else { return };
        let ms = now_ms() - self.t0;
        self.frames += 1;
        unsafe {
            rt.BeginDraw();
            let bg = GetSysColor(COLOR_DESKTOP);
            rt.Clear(Some(&D2D1_COLOR_F { r: (bg & 255) as f32 / 255.0, g: (bg >> 8 & 255) as f32 / 255.0, b: (bg >> 16 & 255) as f32 / 255.0, a: 1.0 }));
            if let Some(b) = &self.wall.image {
                let z = b.GetSize();
                for m in monitors() {
                    let m = self.local(&win::monitor_info(m).rcMonitor);
                    rt.PushAxisAlignedClip(&m, D2D1_ANTIALIAS_MODE_ALIASED);
                    rt.DrawBitmap(b, Some(&cover(&m, z.width, z.height)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                    rt.PopAxisAlignedClip();
                }
            }
            if c.eye { let _ = self.draw_eye(&rt, c, (ms / 1000.0) as f32); } // sem memória para o quadro: fica só o papel de parede
            if c.clock { let _ = self.draw_clock(&rt, c); }
            if c.enabled { let _ = self.draw_rain(&rt, c, ms); }
            match rt.EndDraw(None, None) {
                Err(e) if e.code() == D2DERR_RECREATE_TARGET => self.forget_target(),
                Err(e) => diag_hr!("chuva: desenho falhou", e),
                Ok(()) => {}
            }
        }
    }
    unsafe fn draw_rain(&self, rt: &ID2D1RenderTarget, c: &Config, ms: f64) -> Result<()> {
        let rgb = [16, 8, 0].map(|s| (c.color >> s & 255) as f32 / 255.0);
        let brush = |[r, g, b]: [f32; 3]| rt.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a: 1.0 }, None);
        let (body, head) = (brush(rgb)?, brush(rgb.map(|v| v + (1.0 - v) * 0.85))?); // cabeça quase branca: aparece até com a cor grafite
        let cycle = c.cycle_ms.max(1) as f64;
        let (progress, frame, rows) = ((ms % cycle / cycle) as f32, (ms * c.fps.max(1) as f64 / 1000.0) as u32, self.rows as f32); // laço perfeito
        for (i, col) in self.cols.iter().enumerate() {
            let len = col.len as f32;
            let head_row = ((progress * (rows + len) * col.speed * 2.0 + col.offset) % (rows + len)) as u32;
            for k in 0..col.len.min(head_row + 1) {
                let row = head_row - k;
                if row >= self.rows { continue; }
                let (alpha, first) = drop_alpha(k, col.len, c.head_ratio, c.opacity);
                if alpha < 0.004 { continue; }
                let (b, x, y) = (if first { &head } else { &body }, i as f32 * self.cw, row as f32 * self.ch);
                b.SetOpacity(alpha);
                let g = self.chars[glyph(i as u32, row, frame, self.chars.len())];
                rt.DrawText(&[g], &self.font, &rect(x, y, x + self.cw, y + self.ch), b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            }
        }
        Ok(())
    }
}
fn with(f: impl FnOnce(&mut Layer)) { LAYER.with(|l| if let Ok(mut l) = l.try_borrow_mut() { if let Some(l) = l.as_mut() { f(l); } }); }
fn draw() { CFG.with_borrow(|c| with(|l| l.draw(c))); }

impl Window for Layer {
    const CLASS: PCWSTR = w!("VizuRain");
    fn message(h: HWND, msg: u32, wp: WPARAM, _: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_PAINT => { win::paint(h, || ()); draw(); }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_TIMER => if !paused() { draw(); },
            WM_SETTINGCHANGE => { if wp.0 as u32 == SPI_SETDESKWALLPAPER.0 { with(|l| if let Some(rt) = &l.rt { l.wall = Wall { image: load_wallpaper(rt), ..Default::default() }; }); } draw(); }
            WM_DISPLAYCHANGE | WM_SIZE => with(Layer::forget_target),
            WM_NCDESTROY => { LAYER.with(|l| if let Ok(mut l) = l.try_borrow_mut() { if l.as_ref().is_some_and(|l| l.wnd == h) { *l = None; } }); return None; } // o Explorer reiniciou e levou a janela junto
            _ => return None,
        }
        win::HANDLED
    }
}

fn open(c: &Config) -> vizu_core::error::Res<()> {
    let Some((parent, icons)) = wallpaper_parent() else { diag::note("chuva", "camada do papel de parede não encontrada", S_OK, ""); return Ok(()) };
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(parent, &mut rc);
        let (mut w, mut h) = (rc.right, rc.bottom);
        if w <= 0 || h <= 0 { (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)); }
        let dw = fonts::dwrite()?;
        let font = dw.CreateTextFormat(w!("Consolas"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 16.0, w!("en-us"))?;
        font.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        let mut tm = DWRITE_TEXT_METRICS::default();
        let measured = dw.CreateTextLayout(&[0x30A2], &font, 100.0, 100.0).and_then(|l| l.GetMetrics(&mut tm)).is_ok() && tm.width > 2.0 && tm.height > 2.0;
        let (cw, ch) = if measured { (tm.width + 2.0, tm.height) } else { (12.0, 18.0) };
        let (n, rows) = ((w as f32 / cw) as u32 + 1, (h as f32 / ch) as u32 + 1);
        let mut rand = Rand(0xC0FFEE ^ (w as u32).wrapping_mul(31) ^ (h as u32).wrapping_mul(17) ^ (c.cycle_ms / 1000));
        // Filha comum: o papel de parede e a chuva saem opacos. No 24H2 o Progman é composto pelo DWM sem bitmap próprio e uma filha comum
        // fica invisível ali; em camadas com opacidade total (Windows 8+, o manifesto declara Windows 10) ela aparece e o Direct2D desenha nela.
        let ex = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | if icons.is_some() { WS_EX_LAYERED } else { WINDOW_EX_STYLE(0) };
        let wnd = win::create::<Layer>(ex, "", WS_CHILD | WS_VISIBLE | WS_DISABLED, Place::new(0, 0, w, h), Some(parent))?;
        if icons.is_some() {
            let _ = SetLayeredWindowAttributes(wnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowPos(wnd, icons, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); // logo abaixo dos ícones
        }
        let cols = columns(n, rows, &mut rand);
        LAYER.set(Some(Layer { wnd, progman: icons.is_some(), origin: POINT { x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN) }, rt: None, wall: Wall::default(),
            font, chars: charset(c), cols, rows, cw, ch, t0: now_ms(), frames: 0, clock: Default::default(), eye: eye::Eye::new(rand) }));
        win::timer(wnd, 1, if c.enabled { 1000 / c.fps.max(1) } else if c.eye { 1000 / 24 } else { 1000 }); // só o relógio: 1 quadro por segundo
        draw();
        diag::log(&format!("chuva: ligada ({})", if icons.is_some() { "Progman/24H2" } else { "WorkerW" }));
    }
    Ok(())
}

/// Guarda os ajustes; com a camada ligada, também os aplica.
pub fn update_config(c: Config) {
    let was = running();
    CFG.set(c);
    if was { stop(); start(); }
}
pub fn should_run() -> bool { CFG.with_borrow(|c| c.enabled || c.clock || c.eye) }
pub fn running() -> bool { LAYER.with_borrow(|l| l.is_some()) }
pub fn start() {
    if running() { return; }
    let c = CFG.with_borrow(Clone::clone);
    if let Err(e) = open(&c) { diag::note("chuva", "a janela não abriu", S_OK, &e.to_string()); }
}
pub fn stop() { if let Some(l) = LAYER.take() { win::kill_timer(l.wnd, 1); unsafe { let _ = DestroyWindow(l.wnd); } } }
/// Para a inspeção: camada usada, quadros desenhados e o motivo da pausa.
#[derive(Debug, Clone, Default)]
pub struct Status { pub progman: bool, pub frames: u64, pub paused: &'static str }
pub fn status() -> Option<Status> { LAYER.with_borrow(|l| l.as_ref().map(|l| Status { progman: l.progman, frames: l.frames, paused: PAUSED.get() })) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caracteres_e_colunas() {
        let c = |charset, custom: &str| super::charset(&Config { charset, custom_chars: custom.into(), ..Default::default() });
        assert_eq!((c(0, "").len(), c(1, "").len(), c(2, "ab").len(), c(2, "").len()), (96, 62, 2, 96));
        let make = || columns(200, 60, &mut Rand(0xC0FFEE));
        assert_eq!(make(), make()); // sempre a mesma chuva
        assert!(make().iter().all(|c| (0.5..1.0).contains(&c.speed) && c.offset <= 60.0 && (5..25).contains(&c.len)));
        assert!(columns(3, 1, &mut Rand(1)).iter().all(|c| c.len == 5)); // tela minúscula
        for (i, ratio, opacity, alpha, head) in [(0, 0.0, 0.22, 0.66, true), (2, 0.15, 0.22, 0.66, true), (3, 0.15, 0.5, 0.425, false)] {
            let got = drop_alpha(i, 20, ratio, opacity);
            assert!((got.0 - alpha).abs() < 1e-5 && got.1 == head, "{i}: {got:?}");
        }
        assert!(glyph(7, 9, 0, 96) == glyph(7, 9, 5, 96) && (0..50).any(|f| glyph(7, 9, f * 6, 96) != glyph(7, 9, 0, 96)));
    }
    #[test]
    fn preencher() {
        assert_eq!(cover(&rect(100.0, 0.0, 300.0, 100.0), 100.0, 100.0), rect(100.0, -50.0, 300.0, 150.0));
        assert_eq!(cover(&rect(0.0, 0.0, 100.0, 200.0), 50.0, 50.0), rect(-50.0, 0.0, 150.0, 200.0));
    }
}
