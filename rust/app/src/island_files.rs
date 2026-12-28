//! Fonte: IslandFiles.inc.h (soltar e guardar arquivos na ilha). Dono: B.
//! Receber arquivos arrastados (Guardar ou um alvo por formato) e a aba Arquivos. A conversão é a mesma da conversão rápida (batches).
//! A ilha guarda só o CAMINHO (ilha-arquivos.txt): o arquivo original nunca é movido, copiado nem apagado por ela.
use crate::{agenda::replace_file, batches, island::{self, inset, Pen}, island_open::{CLEAR, CONV, CUT0, FILE0, FMT0, TAB_ICONS, FILES_TAB}};
use std::{cell::{Cell, RefCell}, panic::{catch_unwind, AssertUnwindSafe}, path::{Path, PathBuf}, sync::Arc};
use vizu_core::{convert, diag, dib::Dib, i18n::t, island_live::{drop_at, drop_tile, TILE_PAD}, jobs::{Action, Job}, media::Cover, office, ops::Format, reg::read_bool, text::*, tf, ui::*, win::{take_box, Com, Target}};
use windows::{core::{implement, Ref, Result, BOOL, HRESULT}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM},
    System::{Com::*, Ole::*, SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS}}, UI::{Shell::{Common::ITEMIDLIST, *}, WindowsAndMessaging::{KillTimer, WM_APP}}}};

/// A ilha aceita arquivos arrastados.
pub fn receives() -> bool { read_bool("IslandDrop", true) }

pub const SHOWN: usize = 5;
const MAX: usize = 50;
const FORMATS: [Format; 4] = [Format::Png, Format::Jpg, Format::Pdf, Format::Webp];
/// Miniatura lida (o Pic vai no LPARAM).
pub const PICTURE: u32 = WM_APP + 72;

#[derive(Clone, Default)]
struct File { path: PathBuf, /** Miniatura (ou ícone do Windows), lida em segundo plano. */ pic: Option<Arc<Cover>>, asked: bool, missing: bool, sel: bool }
#[derive(Default)]
struct Shelf {
    /// O mais novo fica no fim.
    v: Vec<File>, loaded: bool,
    /// Escolhendo o formato da conversão.
    formats: bool,
    /// Quantos dos mais novos a rolagem deixou de fora.
    skip: usize,
}
impl Shelf {
    /// Índice do primeiro cartão à vista.
    fn first(&mut self) -> usize { let most = self.v.len().saturating_sub(SHOWN); self.skip = self.skip.min(most); most - self.skip }
    fn selected(&self) -> Vec<PathBuf> { self.v.iter().filter(|f| f.sel && !f.missing).map(|f| f.path.clone()).collect() }
    /// Os recebidos agora ficam selecionados.
    fn add(&mut self, paths: &[PathBuf]) {
        for f in &mut self.v { f.sel = false; }
        for p in paths {
            self.v.retain(|f| !eq_ignore_case(&f.path.to_string_lossy(), &p.to_string_lossy()));
            self.v.push(File { path: p.clone(), sel: true, ..Default::default() });
        }
        self.v.drain(..self.v.len().saturating_sub(MAX));
        self.skip = 0;
    }
}
/// Arquivos arrastados por cima de uma ilha.
#[derive(Clone, Default)]
struct Over { at: HWND, files: Vec<PathBuf>, /** 0 Guardar, 1 em diante o formato. */ zone: Option<usize>, /** O que `converts` disse deles. */ can: u8 }
thread_local! {
    static SHELF: RefCell<Shelf> = RefCell::default();
    static OVER: RefCell<Over> = RefCell::default();
    static OUT: Cell<bool> = const { Cell::new(false) }; // arrastando daqui para fora: não recebe o próprio arquivo
}
fn shelf<T>(f: impl FnOnce(&mut Shelf) -> T) -> T { SHELF.with_borrow_mut(f) }
/// Há arquivos arrastados sobre esta ilha.
pub fn receiving(h: HWND) -> bool { OVER.with_borrow(|o| !o.files.is_empty() && o.at == h) }
pub fn can() -> u8 { OVER.with_borrow(|o| o.can) }
pub fn set_formats(on: bool) { shelf(|s| s.formats = on); }
/// `by` > 0: mostra os mais antigos.
pub fn scroll(by: i32) { shelf(|s| { s.skip = s.skip.saturating_add_signed(by as isize); s.first(); }); }

/// O que a seleção inteira aceita: 0 nada, 1 só PDF (Word, Excel, PowerPoint), 2 todos os formatos.
fn converts(files: &[PathBuf]) -> u8 {
    if files.is_empty() || !files.iter().all(|p| is_file(p)) { return 0; }
    if files.iter().all(|p| batches::kinds(std::slice::from_ref(p)) & (batches::IMAGE | batches::PALETTE | batches::FONT) != 0) { 2 } else if files.iter().all(|p| office::is_office_doc(p)) { 1 } else { 0 }
}

// ---------- a lista gravada (UTF-8 com BOM, um caminho por linha, como o C++) ----------
fn write_list(p: &Path, v: &[File]) -> vizu_core::error::Res<()> {
    let mut s = String::from("\u{FEFF}");
    for f in v.iter().filter_map(|f| f.path.to_str()) { s.push_str(f); s.push_str("\r\n"); } // caminho com letra inválida não cabe em UTF-8: fica só até fechar
    replace_file(p, s.as_bytes()) // grava ao lado e troca no fim: uma falha não apaga a lista antiga
}
fn read_list(b: &[u8]) -> Vec<File> {
    let s = String::from_utf8_lossy(b);
    s.strip_prefix('\u{FEFF}').unwrap_or(&s).lines().map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty()).take(MAX).map(|l| File { path: l.into(), ..Default::default() }).collect()
}
fn save() {
    let v = shelf(|s| s.v.clone());
    let done = data_path("ilha-arquivos.txt").map_or(Ok(()), |p| write_list(&p, &v));
    if let Err(e) = done { diag::log(&format!("ilha: não gravou a lista de arquivos: {e}")); }
}
pub fn load() {
    if shelf(|s| std::mem::replace(&mut s.loaded, true)) { return; }
    if let Some(b) = data_path("ilha-arquivos.txt").and_then(|p| std::fs::read(p).ok()) { shelf(|s| s.v = read_list(&b)); }
}

// ---------- miniaturas (em segundo plano: o arquivo pode estar numa rede lenta) ----------
struct Pic { path: PathBuf, pic: Option<Arc<Cover>>, missing: bool }
fn cover_of(d: &Dib) -> Arc<Cover> { Arc::new(Cover { w: d.w, h: d.ht, bgra: d.pixels().to_vec() }) }
/// `recheck`: ao abrir, confere de novo se os arquivos existem.
pub fn pictures(h: HWND, recheck: bool) {
    let ask: Vec<(PathBuf, bool)> = shelf(|s| { // caminho, falta a miniatura
        if recheck { for f in &mut s.v { f.asked = false; } }
        let first = s.first();
        s.v.iter_mut().skip(first).take(SHOWN).filter_map(|f| (!std::mem::replace(&mut f.asked, true)).then(|| (f.path.clone(), f.pic.is_none()))).collect()
    });
    if ask.is_empty() { return; }
    let to = Target::new(h);
    std::thread::spawn(move || {
        let _com = Com::sta();
        for (path, lacks) in ask {
            let missing = !path.exists() && std::fs::symlink_metadata(&path).is_err();
            let find = || convert::cached_thumb(&path).map(|r| r.0).ok()
                .or_else(|| is_file(&path).then(|| convert::render_file(&path, 160, 0).ok()).flatten().map(|r| r.dib))
                .or_else(|| convert::icon_image(&path).ok()).map(|d| cover_of(&d));
            let pic = if lacks && !missing { catch_unwind(AssertUnwindSafe(find)).ok().flatten() } else { None }; // sem miniatura: fica o desenho do documento
            to.post_box(PICTURE, 0, Pic { path, pic, missing });
        }
    });
}
pub fn arrived(lp: LPARAM) {
    let Some(r) = (unsafe { take_box::<Pic>(lp) }) else { return };
    shelf(|s| for f in s.v.iter_mut().filter(|f| f.path == r.path) { if r.pic.is_some() { f.pic = r.pic.clone(); } f.missing = r.missing; });
}

// ---------- desenho ----------
/// Cabe inteira em `r`, sem cortar.
fn picture(d: &Pen, f: &File, r: Rect) {
    let dim = if f.missing { 0.42 } else { 1.0 };
    let bmp = f.pic.as_ref().filter(|c| c.w > 0 && c.h > 0 && c.bgra.len() >= c.w as usize * c.h as usize * 4).and_then(|c| {
        let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, ..Default::default() };
        unsafe { d.p.rt.CreateBitmap(D2D_SIZE_U { width: c.w, height: c.h }, Some(c.bgra.as_ptr() as _), c.w * 4, &bp) }.ok().map(|b| (b, c.w as f32, c.h as f32))
    });
    let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    if let Some((b, bw, bh)) = bmp {
        let k = ((r.right - r.left) / bw).min((r.bottom - r.top) / bh) / 2.0;
        unsafe { d.p.rt.DrawBitmap(&b, Some(&rect(cx - bw * k, cy - bh * k, cx + bw * k, cy + bh * k)), d.a * dim, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
        return;
    }
    let (x, c) = (cx - 21.0 * d.s, fade(d.c.text, dim)); // ainda sem miniatura: folha com a extensão
    d.icon("M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6", x, r.top, 42.0, c, 1.2);
    let e: String = ext_of(&f.path).to_uppercase().chars().skip(1).take(4).collect();
    d.text(&e, x, r.top + 20.0 * d.s, 42.0 * d.s, 14.0, 9.0, c, MEDIUM, CENTER);
}
pub fn panel_h() -> f32 { if shelf(|s| s.v.is_empty()) { 132.0 } else { 128.0 } }
/// A aba Arquivos.
pub fn panel(d: &mut Pen, x: f32, y: f32, w: f32) {
    let (s, c, right, g) = (d.s, d.c, x + w, 10.0 * d.s);
    let (n, shown, formats, sel) = shelf(|s| { let first = s.first(); (s.v.len(), s.v[first..].iter().take(SHOWN).cloned().collect::<Vec<_>>(), s.formats, s.selected()) });
    if n == 0 {
        return d.empty(x, y, w, 132.0, TAB_ICONS[FILES_TAB], t("Nenhum arquivo guardado", "No files saved", "Ningún archivo guardado"),
            if receives() { t("Arraste um arquivo até a ilha.", "Drag a file onto the island.", "Arrastra un archivo hasta la isla.") } else { t("Receber arquivos está desligado nas Configurações.", "Receiving files is turned off in Settings.", "Recibir archivos está desactivado en la Configuración.") }, false);
    }
    let cw = (w - 4.0 * g) / 5.0;
    for (i, f) in shown.iter().enumerate() {
        let cx = x + i as f32 * (cw + g);
        let r = rect(cx, y, cx + cw, y + 86.0 * s);
        let cut = rect(r.right - 28.0 * s, y + 4.0 * s, r.right - 4.0 * s, y + 28.0 * s);
        let hc = d.hit(CUT0 + i as i32, cut); // o x vem antes: fica por cima do cartão
        let hv = hc.max(d.hit(FILE0 + i as i32, r));
        d.card(r, 14.0 * s, hv);
        if f.sel && !f.missing { d.p.stroke(inset(r, 0.75 * s), 13.25 * s, d.k(c.acc, 1.0), 1.5 * s); }
        picture(d, f, rect(cx + 12.0 * s, y + 12.0 * s, cx + cw - 12.0 * s, y + 54.0 * s));
        let name = if f.missing { t("Não encontrado", "Not found", "No encontrado").into() } else { name_of(&f.path) };
        d.text(&name, cx + 8.0 * s, y + 61.0 * s, cw - 16.0 * s, 16.0, 12.0, if f.missing { c.text2 } else { c.text }, NORMAL, CENTER);
        if hv > 0.0 {
            d.p.fill(cut, 12.0 * s, d.k(c.bg, hv));
            d.p.fill(cut, 12.0 * s, d.k(c.card2, hv * (0.6 + 0.4 * hc)));
            d.icon("M18 6L6 18M6 6l12 12", cut.left + 5.5 * s, cut.top + 5.5 * s, 13.0, mix(rgba(0, 0.0), c.text, hv), 2.0);
        }
    }
    // rodapé: quantos, ou os formatos da conversão
    let y = y + 96.0 * s;
    let (can, k, mut bx) = (converts(&sel), sel.len(), right);
    let text = if formats && can > 0 {
        for (i, f) in FORMATS.iter().enumerate().rev().filter(|(_, f)| can == 2 || **f == Format::Pdf) { bx -= d.button(Some(FMT0 + i as i32), f.name(), bx, y, None, false) + 8.0 * s; }
        t("Converter para", "Convert to", "Convertir a").into()
    } else {
        bx -= d.button(Some(CLEAR), t("Limpar tudo", "Clear all", "Quitar todo"), bx, y, None, false) + 8.0 * s;
        bx -= d.button((can > 0).then_some(CONV), t("Converter", "Convert", "Convertir"), bx, y, None, false) + 8.0 * s;
        match (k, can, n) {
            (1, 0, _) => t("Este tipo não converte", "This type can't be converted", "Este tipo no se convierte").into(),
            (1.., 0, _) => tf!(("{} selecionados · nem todos convertem", "{} selected · not all can be converted", "{} seleccionados · no todos se convierten"), k),
            (1.., _, SHOWN_1..) => tf!(("{} de {} selecionados · role para ver mais", "{} of {} selected · scroll to see more", "{} de {} seleccionados · desplaza para ver más"), k, n),
            (1, ..) => t("1 selecionado", "1 selected", "1 seleccionado").into(),
            (1.., ..) => tf!(("{} selecionados", "{} selected", "{} seleccionados"), k),
            (0, _, SHOWN_1..) => tf!(("{} arquivos · role para ver mais", "{} files · scroll to see more", "{} archivos · desplaza para ver más"), n),
            (0, _, 1) => t("1 arquivo · clique para escolher", "1 file · click to select", "1 archivo · haz clic para elegir").into(),
            _ => tf!(("{} arquivos · clique para escolher", "{} files · click to select", "{} archivos · haz clic para elegir"), n),
        }
    };
    let text: String = text;
    d.text(&text, x, y, bx - x, 32.0, 12.0, c.text2, NORMAL, LEFT);
}
const SHOWN_1: usize = SHOWN + 1;

fn formats_for(can: u8) -> usize { if can == 2 { FORMATS.len() } else { can as usize } }
fn format_at(can: u8, zone: usize) -> Format { if can == 1 { Format::Pdf } else { FORMATS[zone.clamp(1, FORMATS.len()) - 1] } }
/// Um arquivo está sobre a ilha: Guardar e um alvo por formato. O lugar dos alvos vem de drop_tile, a mesma conta que diz onde o cursor está.
pub fn draw_drop(d: &mut Pen, r: &Rect) {
    let (s, all, c) = (d.s, d.a, d.c);
    let (can, zone) = OVER.with_borrow(|o| (o.can, o.zone));
    let n = formats_for(can);
    for i in 0..=n.max(1) { // o que não converte mostra um alvo apagado, que explica por quê
        let k = drop_tile(i, n.max(1), (r.right - r.left) / s);
        let q = rect(r.left + k.0 * s, r.top + TILE_PAD * s, r.left + k.1 * s, r.bottom - TILE_PAD * s);
        if q.right - q.left < 20.0 * s || q.bottom - q.top < 20.0 * s { continue; } // ainda crescendo
        let on = d.an.get(980 + i as i32, if zone == Some(i) { 1.0 } else { 0.0 });
        d.a = all * if i > 0 && n == 0 { 0.42 } else { 1.0 };
        if on > 0.0 { d.p.fill(q, 18.0 * s, d.k(Color { a: 0.14, ..c.acc }, on)); }
        if on < 1.0 { d.dashed(q, 18.0 * s, d.k(c.text2, 1.0 - on)); }
        if on > 0.0 { d.p.stroke(inset(q, 0.75 * s), 17.25 * s, d.k(c.acc, on), 1.5 * s); }
        let conv = t("Converter", "Convert", "Convertir");
        let (name, sub) = if i == 0 { (t("Guardar", "Save", "Guardar"), t("Fica na aba Arquivos", "Stays in the Files tab", "Queda en Archivos")) } else if n > 0 { (format_at(can, i).name(), conv) }
            else { (conv, t("Este tipo não converte", "This type can't be converted", "Este tipo no se convierte")) };
        let (cx, y, tw) = ((q.left + q.right) / 2.0, (q.top + q.bottom) / 2.0 - 37.0 * s, q.right - q.left - 12.0 * s);
        d.icon(if i > 0 { "M17 1l4 4-4 4M3 11V9a4 4 0 0 1 4-4h14M7 23l-4-4 4-4M21 13v2a4 4 0 0 1-4 4H3" } else { "M12 3v12M7 10l5 5 5-5M4 21h16" }, cx - 13.0 * s, y, 26.0, mix(c.text, c.acc, on), 1.5);
        d.text(name, cx - tw / 2.0, y + 36.0 * s, tw, 20.0, 14.0, c.text, MEDIUM, CENTER);
        d.text(sub, cx - tw / 2.0, y + 58.0 * s, tw, 16.0, 12.0, c.text2, NORMAL, CENTER);
    }
    d.a = all;
}

/// Cria arquivos novos; o aviso mostra o progresso e o resultado.
fn convert_to(files: Vec<PathBuf>, f: Format, can: u8) {
    let mut j = Job { format: f, ..batches::base_job() };
    if can == 1 { j.action = Action::OfficePdf; }
    batches::start_one(files, j, &tf!(("Convertendo para {}", "Converting to {}", "Convirtiendo a {}"), f.name()));
}
/// Cliques da aba; false = não é daqui.
pub fn act(h: HWND, id: i32) -> bool {
    let at = |from: i32| (from..from + SHOWN as i32).contains(&id).then(|| shelf(|s| s.first() + (id - from) as usize));
    if let Some(i) = at(FILE0) { shelf(|s| if let Some(f) = s.v.get_mut(i).filter(|f| !f.missing) { f.sel = !f.sel; }); }
    else if let Some(i) = at(CUT0) { shelf(|s| if i < s.v.len() { s.v.remove(i); }); save(); }
    else if id == CLEAR { shelf(|s| { s.v.clear(); s.formats = false; }); save(); }
    else if id == CONV { set_formats(true); }
    else if (FMT0..FMT0 + FORMATS.len() as i32).contains(&id) {
        set_formats(false);
        let sel = shelf(|s| s.selected());
        let can = converts(&sel);
        if can > 0 { convert_to(sel, FORMATS[(id - FMT0) as usize], can); }
    } else { return false; }
    pictures(h, false);
    island::render(h, true);
    true
}

// ---------- receber (IDropTarget) ----------
fn dropped(o: Option<&IDataObject>) -> Vec<PathBuf> {
    let f = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    let Some(Ok(mut m)) = o.map(|o| unsafe { o.GetData(&f) }) else { return vec![] };
    let r = unsafe {
        let h = HDROP(m.u.hGlobal.0);
        (0..DragQueryFileW(h, u32::MAX, None).min(MAX as u32)).map(|i| {
            let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
            DragQueryFileW(h, i, Some(&mut b));
            path_from_wide(&b)
        }).filter(|p| !p.as_os_str().is_empty()).collect()
    };
    unsafe { ReleaseStgMedium(&mut m); }
    r
}
#[implement(IDropTarget)]
struct Drop { /** A ilha deste monitor. */ h: HWND, /** A imagem do arquivo que segue o cursor. */ help: Option<IDropTargetHelper> }
impl Drop {
    /// Só copiar ou atalho: nunca "mover", que faria a origem apagar o arquivo.
    fn over(&self, q: &POINTL, allowed: DROPEFFECT) -> DROPEFFECT {
        let (r, s) = island::body(self.h);
        let z = OVER.with_borrow(|o| (!o.files.is_empty()).then(|| {
            let at = |v: i32, from: i32| (v - from) as f32 / s;
            drop_at(at(q.x, r.left), at(q.y, r.top), at(r.right, r.left), at(r.bottom, r.top), formats_for(o.can))
        }));
        if OVER.with_borrow_mut(|o| std::mem::replace(&mut o.zone, z)) != z { island::render(self.h, true); }
        if z.is_none() { DROPEFFECT_NONE } else if allowed.contains(DROPEFFECT_COPY) { DROPEFFECT_COPY } else { allowed & DROPEFFECT_LINK }
    }
    fn end() { OVER.with_borrow_mut(|o| { o.files.clear(); o.zone = None; }); } // `can` fica: a camada ainda esmaece com ele
}
/// Panic não pode atravessar o COM (o panic hook já registrou).
fn guard(f: impl FnOnce()) -> Result<()> { catch_unwind(AssertUnwindSafe(f)).map_err(|_| E_FAIL.into()) }
fn point(q: &POINTL) -> POINT { POINT { x: q.x, y: q.y } }
#[allow(clippy::not_unsafe_ptr_arg_deref)] // assinatura do COM: o ponteiro vem do Windows
impl IDropTarget_Impl for Drop_Impl {
    fn DragEnter(&self, o: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, q: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        guard(|| unsafe {
            let files = if receives() && !OUT.get() { dropped(o.as_ref()) } else { vec![] };
            if !files.is_empty() { for t in [3, 4] { let _ = KillTimer(Some(self.h), t); } } // não abre nem fecha enquanto recebe
            let can = converts(&files);
            OVER.with_borrow_mut(|v| *v = Over { at: self.h, can: if files.is_empty() { v.can } else { can }, files, zone: None });
            *e = self.over(q, *e);
            if let (Some(k), Some(o)) = (&self.help, o.as_ref()) { let _ = k.DragEnter(self.h, o, &point(q), *e); }
        })
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, q: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        guard(|| unsafe { *e = self.over(q, *e); if let Some(k) = &self.help { let _ = k.DragOver(&point(q), *e); } })
    }
    fn DragLeave(&self) -> Result<()> { // saiu ou desistiu: volta para como estava
        guard(|| { Drop::end(); island::render(self.h, true); if let Some(k) = &self.help { unsafe { let _ = k.DragLeave(); } } })
    }
    fn Drop(&self, o: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, q: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        guard(|| unsafe {
            *e = self.over(q, *e);
            if let (Some(k), Some(o)) = (&self.help, o.as_ref()) { let _ = k.Drop(o, &point(q), *e); }
            let got = OVER.with_borrow(Over::clone);
            Drop::end();
            if *e == DROPEFFECT_NONE || got.files.is_empty() { return island::render(self.h, true); }
            load();
            shelf(|s| { s.add(&got.files); s.formats = false; }); // convertendo ou não, o caminho fica na aba Arquivos
            save();
            let (busy, z) = (batches::busy(), got.zone.unwrap_or(0));
            if z > 0 { convert_to(got.files, format_at(got.can, z), got.can); } // ocupado: só avisa, e o arquivo espera na aba
            if z > 0 && !busy { island::show_job(self.h); } else { island::show_files(self.h); }
        })
    }
}
/// A ilha passa a receber arquivos. false: segue sem isso (e sem unregister).
pub fn register(h: HWND) -> bool {
    unsafe {
        if OleInitialize(None).is_err() { return false; }
        let help = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let ok = RegisterDragDrop(h, &IDropTarget::from(Drop { h, help })).is_ok();
        if !ok { OleUninitialize(); }
        ok
    }
}
pub fn unregister(h: HWND) {
    unsafe { let _ = RevokeDragDrop(h); OleUninitialize(); }
    if OVER.with_borrow(|o| o.at == h) { OVER.take(); }
}

// ---------- levar da ilha para uma pasta ou programa: sempre cópia ou atalho, o original fica onde está ----------
#[implement(IDropSource)]
struct Source;
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, esc: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT { if esc.as_bool() { DRAGDROP_S_CANCEL } else if keys.contains(MK_LBUTTON) { S_OK } else { DRAGDROP_S_DROP } }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT { DRAGDROP_S_USEDEFAULTCURSORS }
}
/// `card`: qual dos cartões à vista. Se ele está selecionado, leva a seleção inteira.
pub fn drag_out(h: HWND, card: usize) {
    let Some(paths) = shelf(|s| { let i = s.first() + card; s.v.get(i).filter(|f| !f.missing).map(|f| if f.sel { s.selected() } else { vec![f.path.clone()] }) }) else { return };
    let mut ids: Vec<*const ITEMIDLIST> = vec![];
    for p in &paths { let mut id = std::ptr::null_mut(); if unsafe { SHParseDisplayName(&hp(p), None, &mut id, 0, None) }.is_ok() { ids.push(id); } }
    unsafe {
        if !ids.is_empty() { if let Ok(o) = SHCreateDataObject::<_, IDataObject>(None, Some(&ids), None::<&IDataObject>) {
            OUT.set(true);
            island::set_menu(h, true); // a ilha fica aberta
            let _ = SHDoDragDrop(Some(h), &o, &IDropSource::from(Source), DROPEFFECT_COPY | DROPEFFECT_LINK);
            OUT.set(false);
            island::set_menu(h, false);
        } }
        for id in ids { CoTaskMemFree(Some(id as _)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lista_guardada() {
        let p = temp_dir().join("vizu-teste-ilha.txt");
        let mut s = Shelf::default();
        s.add(&(0..60).map(|i| PathBuf::from(format!(r"C:\Fotos\ação {i}.png"))).collect::<Vec<_>>());
        assert!(s.v.len() == MAX && s.first() == 45 && s.selected().len() == MAX);
        s.add(&[r"c:\fotos\AÇÃO 20.PNG".into()]);
        assert!(s.v.len() == MAX && s.selected() == [PathBuf::from(r"c:\fotos\AÇÃO 20.PNG")]); // o repetido vai para o fim
        s.skip = 500;
        assert_eq!((s.first(), s.skip), (0, 45));
        write_list(&p, &s.v).unwrap();
        let b = std::fs::read(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert!(b.starts_with(b"\xEF\xBB\xBFC:\\Fotos\\"));
        assert_eq!(read_list(&b).iter().map(|f| f.path.clone()).collect::<Vec<_>>(), s.v.iter().map(|f| f.path.clone()).collect::<Vec<_>>());
        assert_eq!(read_list(b"a\n\nb\r\n").len(), 2);
    }
    #[test]
    fn o_que_converte() {
        let dir = temp_dir();
        let make = |n: &str| { let p = dir.join(n); std::fs::write(&p, b"x").unwrap(); p };
        let (a, b, c) = (make("vizu-teste-ilha.png"), make("vizu-teste-ilha.docx"), make("vizu-teste-ilha.xyz"));
        let k = |v: &[&PathBuf]| converts(&v.iter().map(|p| (*p).clone()).collect::<Vec<_>>());
        assert_eq!((k(&[]), k(&[&a]), k(&[&b]), k(&[&a, &b]), k(&[&c]), k(&[&a, &dir.join("nao-existe.png")])), (0, 2, 1, 0, 0, 0));
        assert_eq!((format_at(1, 1), format_at(2, 4), formats_for(0), formats_for(1), formats_for(2)), (Format::Pdf, Format::Webp, 0, 1, 4));
        for p in [a, b, c] { let _ = std::fs::remove_file(p); }
    }
    #[test]
    fn recebe_sem_nunca_mover() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        let _com = Com::sta();
        let p = temp_dir().join("vizu-teste-solta.png");
        std::fs::write(&p, b"x").unwrap();
        let item: IShellItem = unsafe { SHCreateItemFromParsingName(&hp(&p), None).unwrap() };
        let o: IDataObject = unsafe { item.BindToHandler(None, &BHID_DataObject).unwrap() };
        let same = |v: &[PathBuf]| v.len() == 1 && eq_ignore_case(&name_of(&v[0]), "vizu-teste-solta.png");
        assert!(same(&dropped(Some(&o))));
        let t = IDropTarget::from(Drop { h: HWND::default(), help: None });
        let enter = |allowed| { let mut e = allowed; unsafe { t.DragEnter(&o, MK_LBUTTON, POINTL { x: 5, y: 5 }, &mut e).unwrap(); } e };
        assert_eq!((enter(DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK), enter(DROPEFFECT_MOVE | DROPEFFECT_LINK), enter(DROPEFFECT_MOVE)), (DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE));
        assert!(receiving(HWND::default()) && can() == 2);
        unsafe { t.DragLeave().unwrap(); }
        assert!(!receiving(HWND::default()));
        vizu_core::reg::write_dword("IslandDrop", 0); // desligado nos ajustes: não aceita nada
        assert_eq!(enter(DROPEFFECT_COPY), DROPEFFECT_NONE);
        let _ = std::fs::remove_file(p);
    }
}
