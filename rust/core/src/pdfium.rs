//! Motor PDFium (o PDF do Chrome): extrai a pdfium.dll do recurso 330 e chama por FFI. Fonte: `Api`, `Engine` e `Render` do PdfPptx.h.
use crate::{dib::Dib, error::{Error, Res}, formats::inflate::gunzip, ops, text::hp};
use std::{ffi::c_void, fs, path::{Path, PathBuf}, sync::{Mutex, MutexGuard}};
use windows::{core::s, Win32::{Foundation::HMODULE, System::LibraryLoader::*}};

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RectF { pub left: f32, pub top: f32, pub right: f32, pub bottom: f32 }
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Matrix { pub a: f32, pub b: f32, pub c: f32, pub d: f32, pub e: f32, pub f: f32 }
/// Ponteiro opaco do PDFium.
pub type H = *mut c_void;

macro_rules! api {
    ($($f:ident = $n:literal ($($a:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(clippy::type_complexity)]
        pub struct Api { $(pub $f: unsafe extern "C" fn($($a),*) $(-> $r)?),* }
        impl Api { unsafe fn bind(m: HMODULE) -> Option<Self> { Some(Self { $($f: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn($($a),*) $(-> $r)?>(GetProcAddress(m, s!($n))?)),* }) } }
    };
}
api! {
    init = "FPDF_InitLibrary"();
    load_mem = "FPDF_LoadMemDocument64"(*const u8, usize, *const i8) -> H;
    close_doc = "FPDF_CloseDocument"(H);
    last_error = "FPDF_GetLastError"() -> u32;
    page_count = "FPDF_GetPageCount"(H) -> i32;
    load_page = "FPDF_LoadPage"(H, i32) -> H;
    close_page = "FPDF_ClosePage"(H);
    page_w = "FPDF_GetPageWidthF"(H) -> f32;
    page_h = "FPDF_GetPageHeightF"(H) -> f32;
    page_box = "FPDF_GetPageBoundingBox"(H, *mut RectF) -> i32;
    rotation = "FPDFPage_GetRotation"(H) -> i32;
    text_load = "FPDFText_LoadPage"(H) -> H;
    text_close = "FPDFText_ClosePage"(H);
    count_chars = "FPDFText_CountChars"(H) -> i32;
    unicode = "FPDFText_GetUnicode"(H, i32) -> u32;
    is_generated = "FPDFText_IsGenerated"(H, i32) -> i32;
    text_object = "FPDFText_GetTextObject"(H, i32) -> H;
    loose_box = "FPDFText_GetLooseCharBox"(H, i32, *mut RectF) -> i32;
    char_origin = "FPDFText_GetCharOrigin"(H, i32, *mut f64, *mut f64) -> i32;
    char_angle = "FPDFText_GetCharAngle"(H, i32) -> f32;
    font_size = "FPDFText_GetFontSize"(H, i32) -> f64;
    fill_color = "FPDFText_GetFillColor"(H, i32, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
    render_mode = "FPDFTextObj_GetTextRenderMode"(H) -> i32;
    obj_matrix = "FPDFPageObj_GetMatrix"(H, *mut Matrix) -> i32;
    obj_font = "FPDFTextObj_GetFont"(H) -> H;
    font_name = "FPDFFont_GetBaseFontName"(H, *mut u8, usize) -> usize;
    font_weight = "FPDFFont_GetWeight"(H) -> i32;
    font_italic = "FPDFFont_GetItalicAngle"(H, *mut i32) -> i32;
    count_objects = "FPDFPage_CountObjects"(H) -> i32;
    get_object = "FPDFPage_GetObject"(H, i32) -> H;
    obj_type = "FPDFPageObj_GetType"(H) -> i32;
    form_count = "FPDFFormObj_CountObjects"(H) -> i32;
    form_object = "FPDFFormObj_GetObject"(H, u32) -> H;
    page_remove = "FPDFPage_RemoveObject"(H, H) -> i32;
    form_remove = "FPDFFormObj_RemoveObject"(H, H) -> i32;
    obj_destroy = "FPDFPageObj_Destroy"(H);
    bitmap_new = "FPDFBitmap_CreateEx"(i32, i32, i32, *mut u8, i32) -> H;
    bitmap_fill = "FPDFBitmap_FillRect"(H, i32, i32, i32, i32, u32) -> i32;
    render_page = "FPDF_RenderPageBitmap"(H, H, i32, i32, i32, i32, i32, i32);
    bitmap_free = "FPDFBitmap_Destroy"(H);
}

/// Versão embutida (pypdfium2 5.15.2, win_amd64); a pasta muda junto com ela.
const FOLDER: &str = "pdfium-5.15.2";
const RESOURCE: u16 = 330;

/// Extrai para %LOCALAPPDATA%\Vizu\<versão>. O que já está no disco é conferido byte a byte com o recurso antes de carregar.
fn extract() -> Result<PathBuf, &'static str> {
    let gz = crate::win::resource(RESOURCE).filter(|r| !r.is_empty()).ok_or("motor de PDF não incluído nesta versão")?;
    let dll = gunzip(gz).filter(|d| d.len() >= 1024).ok_or("motor de PDF danificado")?;
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).ok_or("pasta LOCALAPPDATA indisponível")?).join("Vizu").join(FOLDER);
    let path = dir.join("pdfium.dll");
    if !path.metadata().is_ok_and(|m| m.len() == dll.len() as u64) || !fs::read(&path).is_ok_and(|b| b == dll) {
        let tmp = dir.join("pdfium.dll.tmp");
        let _ = fs::create_dir_all(&dir);
        let _ = fs::remove_file(&tmp); // sobra de uma tentativa interrompida
        if ops::write_new(&tmp, &dll).is_err() || fs::rename(&tmp, &path).is_err() {
            let _ = fs::remove_file(&tmp);
            return Err("não foi possível preparar o motor de PDF");
        }
    }
    Ok(path)
}

/// O motor, com a trava na mão: o PDFium não aceita duas threads. Carregado uma vez por processo; `dll` None = o embutido.
pub struct Engine { api: &'static Api, _lock: MutexGuard<'static, Option<Result<&'static Api, &'static str>>> }
impl std::ops::Deref for Engine { type Target = Api; fn deref(&self) -> &Api { self.api } }
impl Engine {
    pub fn get(dll: Option<&Path>) -> Result<Self, &'static str> {
        static E: Mutex<Option<Result<&'static Api, &'static str>>> = Mutex::new(None);
        let mut lock = E.lock().unwrap_or_else(|p| p.into_inner());
        let api = (*lock.get_or_insert_with(|| unsafe {
            let path = match dll { Some(p) => p.to_owned(), None => extract()? };
            let m = LoadLibraryExW(&hp(&path), None, LOAD_WITH_ALTERED_SEARCH_PATH).map_err(|_| if dll.is_some() { "motor de PDF não encontrado" } else { "o Windows não carregou o motor de PDF" })?;
            let api: &'static Api = Box::leak(Box::new(Api::bind(m).ok_or("motor de PDF incompatível")?));
            (api.init)();
            Ok(api)
        }))?;
        Ok(Self { api, _lock: lock })
    }
}

/// Documento em memória; fecha sozinho.
pub struct Doc<'a> { a: &'a Api, h: H, _data: &'a [u8] }
impl<'a> Doc<'a> {
    pub fn open(a: &'a Api, data: &'a [u8]) -> Result<Self, &'static str> {
        let h = unsafe { (a.load_mem)(data.as_ptr(), data.len(), std::ptr::null()) };
        if h.is_null() { return Err(if unsafe { (a.last_error)() } == 4 { "PDF protegido por senha" } else { "PDF inválido ou danificado" }); }
        Ok(Self { a, h, _data: data })
    }
    pub fn pages(&self) -> i32 { unsafe { (self.a.page_count)(self.h) } }
    pub fn page(&self, i: i32) -> Option<PdfPage<'_>> {
        let h = unsafe { (self.a.load_page)(self.h, i) };
        (!h.is_null()).then_some(PdfPage { a: self.a, h })
    }
}
impl Drop for Doc<'_> { fn drop(&mut self) { unsafe { (self.a.close_doc)(self.h) } } }

/// Página carregada; fecha sozinha.
pub struct PdfPage<'a> { pub a: &'a Api, pub h: H }
impl Drop for PdfPage<'_> { fn drop(&mut self) { unsafe { (self.a.close_page)(self.h) } } }
impl PdfPage<'_> {
    /// Em pontos.
    pub fn size(&self) -> (f32, f32) { unsafe { ((self.a.page_w)(self.h), (self.a.page_h)(self.h)) } }
    /// Com as anotações. Fundo branco ou transparente (aí o resultado sai com alfa pré-multiplicado).
    pub fn render(&self, w: u32, h: u32, transparent: bool) -> Option<Dib> {
        let mut d = Dib::new(w, h)?;
        let (wi, hi, stride) = (w as i32, h as i32, d.stride() as i32);
        unsafe {
            let px = d.pixels_mut();
            let b = (self.a.bitmap_new)(wi, hi, if transparent { 4 } else { 3 }, px.as_mut_ptr(), stride); // BGRA ou BGRx
            if b.is_null() { return None; }
            (self.a.bitmap_fill)(b, 0, 0, wi, hi, if transparent { 0 } else { !0 });
            (self.a.render_page)(b, self.h, 0, 0, wi, hi, 0, 1 /* FPDF_ANNOT */);
            (self.a.bitmap_free)(b);
            for p in px.chunks_exact_mut(4) {
                if !transparent { p[3] = 255; } else if p[3] != 255 { let a = p[3] as u32; for c in &mut p[..3] { *c = (*c as u32 * a / 255) as u8; } }
            }
        }
        Some(d)
    }
}

/// Uma página (de 0) de um PDF em memória, no tamanho pedido, sobre branco.
pub fn render(pdf: &[u8], page: usize, w: u32, h: u32) -> Res<Dib> {
    let a = Engine::get(None).map_err(Error::msg)?;
    let d = Doc::open(&a, pdf).map_err(Error::msg)?;
    i32::try_from(page).ok().and_then(|p| d.page(p)).and_then(|p| p.render(w, h, false)).ok_or_else(|| Error::msg("página não encontrada ou grande demais"))
}
/// Confere se o motor carrega (autoteste). `dll` None = o embutido.
pub fn check(dll: Option<&Path>) -> Res<()> { Engine::get(dll).map(|_| ()).map_err(Error::msg) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embutido() {
        check(None).unwrap();
        let pdf = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj 3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 20 10]/Contents 4 0 R>>endobj 4 0 obj<</Length 24>>stream\n1 0 0 rg 0 0 10 10 re f  \nendstream endobj trailer<</Root 1 0 R>>\n%%EOF";
        let d = render(pdf, 0, 40, 20).unwrap();
        assert_eq!((&d.pixels()[..4], &d.pixels()[39 * 4..][..4]), (&[0, 0, 255, 255][..], &[255u8; 4][..]));
        assert!(render(pdf, 1, 40, 20).is_err() && render(b"nada", 0, 4, 4).is_err() && render(b"", 0, 4, 4).is_err());
        for n in 0..pdf.len() { let _ = render(&pdf[..n], 0, 8, 8); }
        std::thread::scope(|s| for _ in 0..4 { s.spawn(|| for _ in 0..20 { render(pdf, 0, 64, 32).unwrap(); }); });
    }
}
