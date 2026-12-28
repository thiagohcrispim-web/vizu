//! A prévia do Espaço: a janela principal (VizuWnd). Fonte: Vizu.cpp 144-190, 401-784, 1037-1387 e a pintura e o mouse do WndProc 1449-1662. Dono: D.
//! O desenho fica em paint.rs; a leitura dos arquivos e o cache, em load.rs.
mod load;
mod paint;

use crate::{app, explorer, hotkeys, msg, settings, win::{self, HANDLED}};
use load::{Cache, Loaded};
use std::{cell::RefCell, path::{Path, PathBuf}, rc::Rc};
use vizu_core::{canvas, config::cfg, convert, dib::Dib, error::{Error, Res}, formats::Info, i18n::t, text::{is_file, name_of}, ui::{anim_speed, hit, rect, Anim, Rect, Surface, ANIM_TICK}, win::{now_ms, take_box}};
use windows::{core::w, Win32::{Foundation::*, Graphics::{Direct2D::{ID2D1Bitmap, ID2D1BitmapBrush}, Gdi::*, Imaging::*}, System::{Com::StructuredStorage::*, DataExchange::*, Memory::*, Ole::{CF_DIB, CF_UNICODETEXT}},
    UI::{Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

const AWAY: POINT = POINT { x: -100_000, y: -100_000 };

/// Arquivo na tela e o jeito de ver. Escala em pixels de tela por pixel "nativo" (nw x nh).
#[derive(Default)]
struct View {
    open: bool, path: PathBuf, name: String, flash: String, info: Option<Info>, file_size: u64, page: i32, pages: i32,
    /// `temp`: miniatura do Windows, até a versão nítida chegar.
    dib: Option<Rc<Dib>>, temp: bool, dib_cx: u32, alpha: bool,
    /// Já é a maior resolução; carregando; ainda falta a primeira versão nítida.
    full: bool, loading: bool, first_full: bool,
    nw: f32, nh: f32, scale: f32, ox: f32, oy: f32, ui: f32, fit: bool, native: bool,
    dragging: bool, gear_hot: bool, bar_hot: i32, arrow_hot: i32,
    /// Conta-gotas: cor 0xRRGGBB e onde está o cursor.
    pick: Option<(u32, POINT)>,
    down: POINT, drag_from: POINT, mouse: POINT,
    started: f64, screen: u32,
    surf: Surface, gpu: Option<ID2D1Bitmap>, checker: Option<ID2D1BitmapBrush>, max_tex: u32, anim: Anim,
    cache: Cache,
}
thread_local! { static ME: RefCell<View> = RefCell::new(View { nw: 1.0, nh: 1.0, scale: 1.0, ui: 1.0, pages: 1, fit: true, screen: 2048, max_tex: 8192, mouse: AWAY, ..Default::default() }); }
fn with<R>(f: impl FnOnce(&mut View) -> R) -> R { ME.with_borrow_mut(f) }

/// Liga a thread que carrega as prévias (WorkerLoop).
pub fn start() { load::start(); }
pub fn is_open() -> bool { with(|v| v.open) }
/// O arquivo na tela.
pub fn path() -> Option<PathBuf> { with(|v| v.open.then(|| v.path.clone())) }

fn client() -> Rect { let mut r = RECT::default(); unsafe { let _ = GetClientRect(app::main_wnd(), &mut r); } rect(0.0, 0.0, r.right as f32, r.bottom as f32) }
fn classic() -> bool { app::theme().classic }
fn redraw() { win::invalidate(app::main_wnd()); }
fn center(a: &Rect) -> (f32, f32) { ((a.left + a.right) / 2.0, (a.top + a.bottom) / 2.0) }

impl View {
    // ---------- layout ----------
    /// Altura reservada embaixo: cápsula de informações e, se houver, a de fontes.
    /// Vizu Classic: barra de cima de 48 px e barra de baixo de 52 px, com a imagem entre elas.
    fn bottom_h(&self) -> f32 { (if classic() { 68.0 } else { 66.0 }) + if self.info.as_ref().is_some_and(|i| !i.fonts.is_empty()) { 38.0 } else { 0.0 } }
    fn area(&self) -> Rect {
        let (c, u) = (client(), self.ui);
        let (top, pad) = if classic() { (64.0, 16.0) } else { (56.0, 18.0) };
        rect(pad * u, top * u, c.right - pad * u, c.bottom - self.bottom_h() * u)
    }
    /// Não amplia além do tamanho real.
    fn fit_scale(&self) -> f32 { let a = self.area(); self.capped((a.right - a.left) / self.nw, (a.bottom - a.top) / self.nh) }
    fn capped(&self, x: f32, y: f32) -> f32 { x.min(y).min(if self.native { 1.0 } else { 2.0 }) }
    fn size_px(&self) -> (f32, f32) { self.dib.as_ref().map_or((1.0, 1.0), |d| (d.w as f32, d.ht as f32)) }
    fn export_size(&self) -> u32 { convert::export_size(&self.info.clone().unwrap_or_default()) }

    fn fit(&mut self) { (self.scale, self.ox, self.oy, self.fit) = (self.fit_scale(), 0.0, 0.0, true); redraw(); }
    fn zoom_to(&mut self, scale: f32, x: f32, y: f32) {
        let ((cx, cy), fit) = (center(&self.area()), self.fit_scale());
        let scale = scale.min(64.0).max(fit * 0.25);
        // mantém fixo o ponto sob o cursor
        self.ox = x - cx - (x - cx - self.ox) * scale / self.scale;
        self.oy = y - cy - (y - cy - self.oy) * scale / self.scale;
        self.scale = scale;
        self.fit = (scale - fit).abs() < 1e-4;
        if self.fit { (self.ox, self.oy) = (0.0, 0.0); }
        self.ensure_resolution();
        redraw();
    }
    /// Pede uma versão maior quando o zoom passa da resolução atual.
    fn ensure_resolution(&mut self) {
        if self.full || self.nw * self.scale <= self.size_px().0 * 1.1 { return; }
        self.full = true;
        let (p, cx) = (self.path.clone(), self.export_size().min(self.max_tex.min(8192)));
        self.cache.request(&p, cx, self.page, false, true, self.screen);
    }
    /// Escala de 1 pixel da imagem por pixel da tela; sem tamanho nativo, do que está na tela.
    fn one(&self) -> f32 { if self.native { 1.0 } else { self.size_px().0 / self.nw } }

    // ---------- exibição ----------
    fn show(&mut self, dib: Option<Rc<Dib>>, temp: bool, alpha: bool, cx: u32) { (self.dib, self.temp, self.alpha, self.dib_cx, self.gpu) = (dib, temp, alpha, cx, None); }
    /// Tamanho "nativo" usado pela escala (pixels reais quando conhecidos).
    fn update_native(&mut self) {
        let (bw, bh) = self.size_px();
        let known = self.info.as_ref().filter(|i| i.w > 0 && i.h > 0);
        self.native = known.is_some_and(|i| i.note.is_empty());
        (self.nw, self.nh) = known.map_or((bw, bh), |i| (i.w as f32, i.h as f32));
        self.full = if self.native { bw.max(bh) as u32 >= self.export_size() } else { self.dib_cx >= 4096 };
    }
    /// Lugar da janela: até 85% da tela, no meio do monitor do Explorer.
    fn place(&self) -> win::Place {
        let (wa, u) = (win::monitor_info(monitor()).rcWork, self.ui);
        let (aw, ah) = ((wa.right - wa.left) as f32, (wa.bottom - wa.top) as f32);
        let (side, bars) = (36.0 * u, (56.0 + self.bottom_h()) * u);
        let s = self.capped((aw * 0.85 - side) / self.nw, (ah * 0.85 - bars) / self.nh);
        let (w, h) = ((self.nw * s + side).max(640.0 * u) as i32, (self.nh * s + bars).max(320.0 * u) as i32);
        win::Place::new(wa.left + (wa.right - wa.left - w) / 2, wa.top + (wa.bottom - wa.top - h) / 2, w, h)
    }

    /// Cor do pixel sob o cursor (0xRRGGBB). None fora da imagem ou em área transparente.
    fn pixel(&self, p: POINT) -> Option<u32> {
        let (d, a) = (self.dib.as_ref()?, self.area());
        if !hit(&a, p) { return None; }
        let ((cx, cy), w, h) = (center(&a), self.nw * self.scale, self.nh * self.scale);
        let (fx, fy) = ((p.x as f32 - (cx + self.ox - w / 2.0)) / w, (p.y as f32 - (cy + self.oy - h / 2.0)) / h);
        if !(0.0..1.0).contains(&fx) || !(0.0..1.0).contains(&fy) { return None; }
        let i = (fy * d.ht as f32) as usize * d.w as usize + (fx * d.w as f32) as usize;
        let px = d.pixels().get(i * 4..i * 4 + 4)?;
        if px[3] < 8 { return None; }
        let un = |v: u8| (v as u32 * 255 / px[3] as u32).min(255); // tira a pré-multiplicação
        Some(un(px[2]) << 16 | un(px[1]) << 8 | un(px[0]))
    }

    // ---------- botões ----------
    fn gear(&self) -> Rect { let u = self.ui; if classic() { rect(16.0 * u, 8.0 * u, 48.0 * u, 40.0 * u) } else { rect(14.0 * u, 12.0 * u, 46.0 * u, 44.0 * u) } }
    /// Barra de cima do Vizu Classic: 1 copiar imagem, 2 abrir no programa padrão, 3 fechar.
    fn bar_button(&self, id: i32) -> Rect { let u = self.ui; let r = client().right - 16.0 * u - (3 - id) as f32 * 44.0 * u; rect(r - 36.0 * u, 6.0 * u, r, 42.0 * u) }
    fn bar_at(&self, p: POINT) -> i32 { if classic() { (1..=3).find(|id| hit(&self.bar_button(*id), p)).unwrap_or(0) } else { 0 } }
    /// Setas de página nas laterais da imagem (InDesign e outros com várias páginas).
    fn arrow(&self, dir: i32) -> Rect {
        let (a, u) = (self.area(), self.ui);
        let (d, cy) = (40.0 * u, center(&a).1);
        let x = if dir < 0 { a.left + 10.0 * u } else { a.right - 10.0 * u - d };
        rect(x, cy - d / 2.0, x + d, cy + d / 2.0)
    }
    fn can_go(&self, dir: i32) -> bool { if dir < 0 { self.page > 0 } else { self.page < self.pages - 1 } }
    fn arrow_at(&self, p: POINT) -> i32 { [-1, 1].into_iter().find(|d| self.pages > 1 && self.can_go(*d) && hit(&self.arrow(*d), p)).unwrap_or(0) }

    fn go(&mut self, delta: i32) {
        let p = (self.page + delta).min(self.pages - 1).max(0);
        if self.pages <= 1 || p == self.page { return; }
        self.page = p;
        let path = self.path.clone();
        match self.cache.get(&path, p).map(|e| (e.dib.clone(), e.alpha, e.cx)) {
            Some((d, alpha, cx)) => self.show(Some(d), false, alpha, cx),
            None => { self.loading = true; self.cache.request(&path, 0, p, false, true, self.screen); }
        }
        redraw();
    }
}
fn monitor() -> HMONITOR { app::file_list().map_or_else(win::primary_monitor, |l| unsafe { MonitorFromWindow(l, MONITOR_DEFAULTTONEAREST) }) }
fn resize_to_content() {
    let p = with(|v| v.place());
    unsafe { let _ = SetWindowPos(app::main_wnd(), Some(HWND_TOPMOST), p.x, p.y, p.w, p.h, SWP_NOACTIVATE | SWP_SHOWWINDOW); }
}

// ---------- abrir e fechar ----------
/// O arquivo em foco em app::file_list() (OpenSelection).
pub fn open_selection() -> Res<()> {
    let Some(l) = app::file_list() else { return Ok(()) };
    match explorer::focused_file(l) {
        Ok((p, near)) => open(&p, near),
        Err(e) => { hotkeys::log(&format!("prévia: {e} · {}", explorer::probe())); Ok(()) } // nada escolhido: o Espaço não faz nada
    }
}
/// Abre `file`; `siblings` são os vizinhos para as setas (OpenPath). Mostra na hora o que houver em cache e carrega o resto em segundo plano.
pub fn open(file: &Path, siblings: Vec<PathBuf>) -> Res<()> {
    if !is_file(file) || with(|v| v.open && v.path == file) { return Ok(()); }
    let dpi = match app::file_list().map_or(0, |l| unsafe { GetDpiForWindow(l) }) { 0 => unsafe { GetDpiForSystem() }, d => d };
    // Sem janela do Explorer ("Abrir com" ou /peek) usa o monitor principal; nunca fica com tamanho zero.
    let wa = win::monitor_info(monitor()).rcWork;
    let cached = with(|v| v.cache.get(file, 0).map(|e| (e.dib.clone(), e.alpha, e.cx, e.pages)));
    let thumb = if cached.is_none() { convert::cached_thumb(file).ok() } else { None }; // instantâneo; a versão nítida chega depois
    let fresh = with(|v| {
        (v.path, v.name, v.page, v.pages) = (file.into(), name_of(file), 0, 1);
        v.file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
        v.info = v.cache.info(file).cloned();
        v.ui = dpi as f32 / 96.0;
        v.screen = match (wa.right - wa.left).max(wa.bottom - wa.top) { n if n > 0 => n as u32, _ => 2048 };
        (v.loading, v.first_full) = (cached.is_none(), cached.is_none());
        let (known, screen) = (v.info.is_some(), v.screen);
        if let Some((d, alpha, cx, pages)) = cached {
            v.show(Some(d), false, alpha, cx);
            v.pages = pages;
            if !known { v.cache.request(file, 1, 0, true, true, screen); } // só faltam as informações
        } else {
            let (d, alpha) = thumb.map_or((None, false), |(d, a)| (Some(Rc::new(d)), a));
            v.show(d, true, alpha, 0);
            v.cache.request(file, 0, 0, !known, true, screen);
        }
        v.update_native();
        let fresh = !std::mem::replace(&mut v.open, true);
        if fresh { v.started = now_ms(); }
        fresh
    });
    if fresh { win::timer(app::main_wnd(), msg::T_ANIM, 15); } // leve fade + escala ao abrir
    resize_to_content();
    with(View::fit);
    hotkeys::update();
    with(|v| for f in siblings { // vizinhos, para as setas não esperarem
        if v.cache.get(&f, 0).is_none() { let (known, screen) = (v.cache.info(&f).is_some(), v.screen); v.cache.request(&f, 0, 0, !known, false, screen); }
    });
    Ok(())
}
pub fn close() {
    if !with(|v| { v.dragging = false; std::mem::take(&mut v.open) }) { return; }
    let h = app::main_wnd();
    win::kill_timer(h, msg::T_REFRESH);
    unsafe { let _ = ReleaseCapture(); let _ = ShowWindow(h, SW_HIDE); }
    with(|v| { v.show(None, false, false, 0); v.path.clear(); });
    hotkeys::update();
}
fn on_loaded(l: Loaded) {
    let mut l = l;
    let dib = l.dib.take().map(Rc::new);
    let refit = with(|v| {
        v.cache.arrived(&l);
        if let Some(d) = &dib { v.cache.put(&l, d.clone(), v.dib.as_ref()); }
        if !v.open || l.path != v.path { return false; }
        if l.cx == 1 { // pedido só das informações
            v.info = l.info;
            v.update_native();
            v.fit();
            return false;
        }
        let Some(d) = dib else { return false };
        if l.info.is_some() { v.info = l.info; }
        v.pages = l.pages;
        redraw();
        if l.page != v.page || !(v.loading || v.temp || l.cx >= v.dib_cx) { return false; }
        v.show(Some(d), false, l.alpha, if l.cx > 0 { l.cx } else { v.screen });
        v.loading = false;
        let old = v.nw;
        v.update_native();
        let first = std::mem::take(&mut v.first_full); // primeira versão nítida: ajusta a janela ao tamanho real
        if !first && (v.fit || old != v.nw) { v.fit(); }
        if l.cx > 0 { v.full = true; }
        first
    });
    if refit { resize_to_content(); with(View::fit); }
}

/// O tema mudou: descarte os recursos do Direct2D (DiscardDeviceResources). A janela é redesenhada em seguida.
pub fn on_theme() { with(View::discard); }

// ---------- teclas ----------
pub fn fit() { with(|v| if v.open { v.fit(); }) }
/// Aproxima ou afasta no meio da imagem.
pub fn zoom(factor: f32) { with(|v| if v.open { let c = center(&v.area()); v.zoom_to(v.scale * factor, c.0, c.1); }) }
pub fn actual_size() { with(|v| if v.open { let c = center(&v.area()); v.zoom_to(v.one(), c.0, c.1); }) }
pub fn change_page(delta: i32) { with(|v| if v.open { v.go(delta); }) }
fn flash(s: &str) { with(|v| v.flash = s.into()); win::timer(app::main_wnd(), msg::T_FLASH, 1500); redraw(); }

/// Dono de um bloco global até a área de transferência aceitá-lo.
struct Global(HGLOBAL);
impl Drop for Global { fn drop(&mut self) { unsafe { let _ = GlobalFree(Some(self.0)); } } }
impl Global {
    fn new(b: &[u8]) -> Res<Self> {
        unsafe {
            let g = Self(GlobalAlloc(GMEM_MOVEABLE, b.len())?);
            let p = GlobalLock(g.0) as *mut u8;
            if p.is_null() { return Err(Error::msg("sem memória")); }
            std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
            let _ = GlobalUnlock(g.0);
            Ok(g)
        }
    }
    unsafe fn give(self, format: u32) -> Res<()> { SetClipboardData(format, Some(HANDLE(self.0 .0)))?; std::mem::forget(self); Ok(()) }
}
fn clipboard(put: impl FnOnce() -> Res<()>) -> Res<()> {
    unsafe {
        OpenClipboard(Some(app::main_wnd()))?;
        let r = EmptyClipboard().map_err(Error::from).and_then(|_| put());
        let _ = CloseClipboard();
        r
    }
}
fn copy_text(s: &str) -> Res<()> {
    let g = Global::new(&s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>())?;
    clipboard(|| unsafe { g.give(CF_UNICODETEXT.0 as u32) })
}
/// PNG em memória, com a transparência.
fn png(d: &Dib) -> Res<Vec<u8>> {
    unsafe {
        let f = canvas::wic()?;
        let b = f.CreateBitmapFromMemory(d.w, d.ht, &canvas::PBGRA32, d.stride() as u32, d.pixels())?;
        let plain = f.CreateFormatConverter()?;
        plain.Initialize(&b, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let st = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let enc = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&st, WICBitmapEncoderNoCache)?;
        let mut fr = None;
        enc.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or_else(|| Error::msg("sem quadro para gravar"))?;
        fr.Initialize(None)?;
        fr.SetSize(d.w, d.ht)?;
        fr.SetPixelFormat(&mut GUID_WICPixelFormat32bppBGRA.clone())?;
        fr.WriteSource(&plain, std::ptr::null())?;
        fr.Commit()?;
        enc.Commit()?;
        let mut st_size = windows::Win32::System::Com::STATSTG::default();
        st.Stat(&mut st_size, windows::Win32::System::Com::STATFLAG_NONAME)?;
        let g = GetHGlobalFromStream(&st)?;
        let p = GlobalLock(g) as *const u8;
        if p.is_null() { return Err(Error::msg("sem memória")); }
        let out = std::slice::from_raw_parts(p, st_size.cbSize as usize).to_vec();
        let _ = GlobalUnlock(g);
        Ok(out)
    }
}
/// CF_DIB de 24 bits, de baixo para cima, sobre branco.
fn dib24(d: &Dib) -> Vec<u8> {
    let row = (d.w as usize * 3 + 3) & !3;
    let mut out = vec![0u8; 40 + row * d.ht as usize];
    for (at, v) in [(0, 40), (4, d.w), (8, d.ht), (12, 1 | 24 << 16)] { out[at..at + 4].copy_from_slice(&v.to_le_bytes()); }
    for (src, dst) in d.pixels().chunks_exact(d.stride()).rev().zip(out[40..].chunks_exact_mut(row)) {
        for (s, o) in src.chunks_exact(4).zip(dst.chunks_exact_mut(3)) { for c in 0..3 { o[c] = s[c].saturating_add(255 - s[3]); } }
    }
    out
}
/// Ctrl+C: copia como PNG (mantém transparência) e como bitmap (sobre branco), na maior resolução.
pub fn copy() {
    let Some((path, full, size, page, shown)) = with(|v| v.open.then(|| (v.path.clone(), v.full, v.export_size(), v.page, v.dib.clone()))) else { return };
    let big = if full { None } else { convert::render_file(&path, size, page as u32).ok().map(|r| Rc::new(r.dib)) };
    let Some(d) = big.or(shown) else { return };
    let r = Global::new(&dib24(&d)).and_then(|bmp| {
        let png = png(&d).and_then(|p| Global::new(&p));
        clipboard(|| unsafe { if let Ok(g) = png { g.give(RegisterClipboardFormatW(w!("PNG")))?; } bmp.give(CF_DIB.0 as u32) })
    });
    match r { Ok(()) => flash(t("Imagem copiada", "Image copied", "Imagen copiada")), Err(e) => app::show(Err(e)) }
}
fn hex(c: u32) -> String { format!("#{c:06X}") }
fn open_outside() { if let Some(p) = path() { close(); win::open(&p.to_string_lossy(), ""); } }

// ---------- janela ----------
fn track_leave(h: HWND) { unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); } }
fn to_client(h: HWND, mut p: POINT) -> POINT { unsafe { let _ = ScreenToClient(h, &mut p); } p }

fn mouse_down(h: HWND, p: POINT) {
    let (gear, bar, arrow) = with(|v| (hit(&v.gear(), p), v.bar_at(p), v.arrow_at(p)));
    match (gear, bar) {
        (true, _) => { close(); app::show(settings::open()); }
        (_, 1) => copy(),
        (_, 2) => open_outside(),
        (_, 3) => close(),
        _ if arrow != 0 => with(|v| v.go(arrow)),
        _ => { with(|v| (v.dragging, v.drag_from, v.down) = (true, p, p)); unsafe { SetCapture(h); } }
    }
}
fn mouse_move(h: HWND, p: POINT) {
    let (neon, bars) = (app::theme().neon, classic());
    let leave = with(|v| {
        let (u, bottom, y, mut leave) = (v.ui, client().bottom, p.y as f32, false);
        let (gear, bar, arrow) = (hit(&v.gear(), p), if v.dragging { 0 } else { v.bar_at(p) }, if v.dragging { 0 } else { v.arrow_at(p) });
        v.mouse = p;
        leave |= neon && !v.dragging && (y < 56.0 * u || y > bottom - 64.0 * u); // luz do cursor nas cápsulas de cima e de baixo
        if (gear, bar, arrow) != (v.gear_hot, v.bar_hot, v.arrow_hot) { (v.gear_hot, v.bar_hot, v.arrow_hot, leave) = (gear, bar, arrow, true); }
        if cfg().picker && !v.dragging {
            let on_bar = gear || bar != 0 || (bars && (y < 48.0 * u || y > bottom - 52.0 * u)); // sem conta-gotas sobre as barras
            let now = if on_bar || arrow != 0 { None } else { v.pixel(p).map(|c| (c, p)) };
            leave |= now.is_some() || v.pick.is_some();
            v.pick = now;
        }
        if v.dragging {
            v.ox += (p.x - v.drag_from.x) as f32;
            v.oy += (p.y - v.drag_from.y) as f32;
            (v.drag_from, v.fit) = (p, false);
            redraw();
        }
        leave
    });
    if leave { track_leave(h); redraw(); }
}
fn mouse_up(p: POINT) {
    let click = with(|v| std::mem::take(&mut v.dragging) && (p.x - v.down.x).abs() < 4 && (p.y - v.down.y).abs() < 4);
    unsafe { let _ = ReleaseCapture(); }
    if !click || !cfg().picker { return; }
    let Some(c) = with(|v| v.pixel(p)) else { return };
    match copy_text(&hex(c)) { Ok(()) => flash(&(hex(c) + t(" copiado", " copied", " copiado"))), Err(e) => app::show(Err(e)) } // clique sem arrastar: copia o HEX
}
fn double_click(p: POINT) {
    with(|v| {
        let d = v.arrow_at(p); // cliques rápidos nas setas
        if d != 0 { v.go(d); } else if v.fit { let s = v.one().max(v.fit_scale() * 2.0); v.zoom_to(s, p.x as f32, p.y as f32); } else { v.fit(); }
    })
}

/// O que a janela principal não trata: msg::LOADED, T_REFRESH, T_FLASH, T_ANIM, pintura, mouse, tamanho.
pub fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match m {
        msg::LOADED => if let Some(l) = unsafe { take_box::<Loaded>(lp) } { on_loaded(*l); },
        WM_TIMER => match wp.0 {
            msg::T_ANIM => { redraw(); if with(|v| (now_ms() - v.started) * anim_speed() as f64) > 180.0 { win::kill_timer(h, wp.0); } }
            id => {
                win::kill_timer(h, id);
                match id {
                    msg::T_REFRESH if is_open() => app::show(open_selection()),
                    msg::T_FLASH => { with(|v| v.flash.clear()); redraw(); }
                    ANIM_TICK => redraw(),
                    _ => {}
                }
            }
        },
        WM_SETCURSOR => {
            let p = to_client(h, win::cursor());
            if !with(|v| hit(&v.gear(), p) || v.arrow_at(p) != 0) { return None; }
            win::set_cursor(IDC_HAND);
            return Some(LRESULT(1));
        }
        WM_MOUSEWHEEL => { let (p, up) = (to_client(h, win::point(lp)), (wp.0 >> 16) as i16 > 0); with(|v| v.zoom_to(v.scale * if up { 1.2 } else { 1.0 / 1.2 }, p.x as f32, p.y as f32)); }
        WM_LBUTTONDOWN => mouse_down(h, win::point(lp)),
        WM_MOUSEMOVE => mouse_move(h, win::point(lp)),
        WM_MOUSELEAVE => { with(|v| (v.mouse, v.gear_hot, v.bar_hot, v.arrow_hot, v.pick) = (AWAY, false, 0, 0, None)); redraw(); }
        WM_LBUTTONUP => mouse_up(win::point(lp)),
        WM_LBUTTONDBLCLK => double_click(win::point(lp)),
        WM_RBUTTONUP => close(),
        WM_SIZE => with(|v| v.surf.resize(win::lo(lp.0), win::hi(lp.0))),
        WM_PAINT => return win::paint(h, || with(|v| v.paint(h))),
        _ => return None,
    }
    HANDLED
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view(w: u32, h: u32) -> View { View { nw: w as f32, nh: h as f32, scale: 1.0, ui: 1.0, dib: Some(Rc::new(Dib::new(w, h).unwrap())), pages: 1, ..Default::default() } }

    #[test]
    fn copias() {
        let _com = vizu_core::win::Com::sta();
        let mut d = Dib::new(2, 2).unwrap();
        d.pixels_mut().copy_from_slice(&[0, 0, 255, 255, 0, 0, 0, 0, 10, 20, 30, 128, 1, 2, 3, 255]);
        let b = dib24(&d);
        assert_eq!((b.len(), &b[40..46], &b[48..54]), (56, &[137, 147, 157, 1, 2, 3][..], &[0, 0, 255, 255, 255, 255][..]));
        assert_eq!(&png(&d).unwrap()[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(hex(0x0A0B0C), "#0A0B0C");
    }
    #[test]
    fn tamanho_nativo_e_paginas() {
        let mut v = view(100, 50);
        v.update_native();
        assert_eq!((v.native, v.nw, v.full, v.one()), (false, 100.0, false, 1.0));
        v.info = Some(Info { w: 4000, h: 2000, ..Default::default() });
        v.update_native();
        assert_eq!((v.native, v.nw, v.full, v.one()), (true, 4000.0, false, 1.0));
        v.info = Some(Info { w: 4000, h: 2000, note: "só a miniatura".into(), ..Default::default() });
        v.update_native();
        assert_eq!((v.native, v.one()), (false, 0.025));
        (v.pages, v.path) = (3, "a.pdf".into());
        assert!(!v.can_go(-1) && v.can_go(1));
        v.go(9);
        assert_eq!((v.page, v.loading, v.can_go(1)), (2, true, false));
    }
}
