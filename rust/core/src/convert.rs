//! Imagem de qualquer arquivo e gravação simples. Sem estado global: roda na thread da janela e nas de trabalho.
//! Nomes de arquivo ficam em `text.rs`; o ToDib do C++ é `Dib::from_bitmap`.
use crate::{canvas::wic, dib::Dib, error::Res, formats::{self, raster::frame_info, unreadable, Info, Rendered}, i18n::t, ops, text::{ext_of, hp}, win::open_stream};
use std::path::Path;
use windows::{core::{Interface, HSTRING, PCWSTR}, Win32::{Foundation::*, Graphics::{Gdi::{DeleteObject, HBITMAP}, Imaging::*}, System::{Com::*, Registry::*},
    UI::Shell::{PropertiesSystem::*, *}}};

/// Assume o HBITMAP devolvido pelo shell. O bool: tem transparência.
fn from_shell(h: HBITMAP) -> Option<(Dib, bool)> {
    let d = Dib::from_bitmap(h);
    unsafe { let _ = DeleteObject(h.into()); }
    let mut d = d?;
    let a = prepare_alpha(&mut d);
    Some((d, a))
}
fn shell_image(p: &Path, cx: u32, flags: SIIGBF) -> Res<(Dib, bool)> {
    let size = SIZE { cx: cx as i32, cy: cx as i32 };
    unsafe { from_shell(SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(&hp(p), None)?.GetImage(size, flags)?).ok_or_else(unreadable) }
}
/// Arquivos .ai modernos são PDF: o gerador de miniaturas de PDF do Windows (Edge/Acrobat) em alta resolução.
fn pdf_handler_image(p: &Path, cx: u32) -> Option<(Dib, bool)> {
    unsafe {
        let read = |key: String| {
            let mut b = [0u16; 256];
            let mut n = size_of_val(&b) as u32;
            (RegGetValueW(HKEY_CLASSES_ROOT, &HSTRING::from(key), PCWSTR::null(), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)) == ERROR_SUCCESS).then(|| crate::text::from_wide(&b))
        };
        let provider = |base: &str| read(format!(r"{base}\ShellEx\{{e357fccd-a995-4576-b01f-234630154e96}}"));
        let id = provider(".pdf").or_else(|| provider(&read(".pdf".into())?)).or_else(|| provider(r"SystemFileAssociations\.pdf"))?;
        let tp: IThumbnailProvider = CoCreateInstance(&CLSIDFromString(&HSTRING::from(id)).ok()?, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER).ok()?;
        let by_stream = || tp.cast::<IInitializeWithStream>()?.Initialize(&open_stream(p)?, STGM_READ.0);
        let by_item = || tp.cast::<IInitializeWithItem>()?.Initialize(&SHCreateItemFromParsingName::<_, _, IShellItem>(&hp(p), None)?, STGM_READ.0);
        let by_file = || tp.cast::<IInitializeWithFile>()?.Initialize(&hp(p), STGM_READ.0);
        by_stream().or_else(|_| by_item()).or_else(|_| by_file()).ok()?;
        let (mut bmp, mut kind) = (HBITMAP::default(), WTS_ALPHATYPE::default());
        tp.GetThumbnail(cx, &mut bmp, &mut kind).ok()?;
        from_shell(bmp)
    }
}

/// Pelos decodificadores do Vizu ou, se não der, pelo Windows (JPG, PNG, HEIC...).
pub fn render_file(p: &Path, cx: u32, page: u32) -> Res<Rendered> {
    let ext = ext_of(p);
    let ours = if formats::handles(&ext) { Some(open_stream(p).map_err(Into::into).and_then(|s| formats::render(&s, &ext, cx, page, true))) } else { None };
    let why = match ours { Some(Ok(r)) => return Ok(r), Some(Err(e)) => Some(e), None => None };
    let one = |(dib, alpha)| Rendered { dib, alpha, pages: 1 };
    if ext == ".ai" { if let Some(r) = pdf_handler_image(p, cx) { return Ok(one(r)); } }
    shell_image(p, cx, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY).map(one).map_err(|e| why.unwrap_or(e))
}
/// Ícone grande, para arquivos sem prévia.
pub fn icon_image(p: &Path) -> Res<Dib> { shell_image(p, 256, SIIGBF_ICONONLY).map(|r| r.0) }
/// A miniatura que o Explorer entrega, com o cache do Windows (inspeção).
pub fn shell_thumb(p: &Path) -> Res<Dib> { shell_image(p, 256, SIIGBF_THUMBNAILONLY).map(|r| r.0) }
/// Só o que já está no cache de miniaturas do Windows (instantâneo). O bool: tem transparência.
pub fn cached_thumb(p: &Path) -> Res<(Dib, bool)> { shell_image(p, 256, SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY | SIIGBF_BIGGERSIZEOK) }

/// Informações de qualquer arquivo, pelos leitores do Vizu ou pelo WIC.
pub fn file_info(p: &Path) -> Res<Info> {
    let ext = ext_of(p);
    if formats::handles(&ext) { return formats::get_info(&open_stream(p)?, &ext); }
    unsafe {
        let f = wic()?;
        let fr = f.CreateDecoderFromFilename(&hp(p), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (w, h, dpi) = frame_info(&fr)?;
        let mut i = Info { w, h, dpi, ..Default::default() };
        let pf = fr.GetPixelFormat()?;
        if let Ok(pi) = f.CreateComponentInfo(&pf).and_then(|c| c.cast::<IWICPixelFormatInfo2>()) {
            let ch = pi.GetChannelCount().unwrap_or(0);
            if ch > 0 { i.bits = pi.GetBitsPerPixel().unwrap_or(0) / ch; }
            if ch >= 4 && (pf == GUID_WICPixelFormat32bppCMYK || pf == GUID_WICPixelFormat64bppCMYK) { i.color = "CMYK".into(); }
            else if ch == 1 && pi.GetNumericRepresentation().is_ok_and(|r| r != WICPixelFormatNumericRepresentationIndexed) { i.color = t("Escala de cinza", "Grayscale", "Escala de grises").into(); }
            else if ch >= 3 { i.color = if ch == 4 { "RGBA" } else { "RGB" }.into(); }
        }
        Ok(i)
    }
}
/// Corrige alfa zerado ou não pré-multiplicado. true = há transparência.
pub fn prepare_alpha(d: &mut Dib) -> bool {
    let px = d.pixels_mut();
    let (mut any, mut translucent, mut premul) = (false, false, true);
    for p in px.chunks_exact(4) { any |= p[3] != 0; translucent |= p[3] != 255; premul &= p[..3].iter().all(|c| *c <= p[3]); }
    if !any { px.chunks_exact_mut(4).for_each(|p| p[3] = 255); }
    else if !premul { px.chunks_exact_mut(4).for_each(|p| for i in 0..3 { p[i] = (p[i] as u32 * p[3] as u32 / 255) as u8; }); }
    any && translucent
}
/// JPEG sobre branco. `quality` de 0 a 1.
pub fn jpeg_bytes(d: &Dib, quality: f32) -> Res<Vec<u8>> { ops::encoded(d, ops::Format::Jpg, quality, 0.0) }

/// Maior tamanho útil para exportar: o nativo, quando conhecido.
pub fn export_size(i: &Info) -> u32 { if i.w > 0 && i.h > 0 && i.note.is_empty() { i.w.max(i.h).min(16384) } else { 4096 } }
/// Documento com tamanho físico segue o DPI escolhido; imagem usa a resolução nativa.
pub fn target_size(i: &Info, dpi: u32) -> u32 {
    if i.page_wmm > 0.0 && i.page_hmm > 0.0 { ((i.page_wmm.max(i.page_hmm) / 25.4 * dpi as f64 + 0.5) as u32).clamp(256, 16384) } else { export_size(i) }
}
/// RGB de cima para baixo sobre branco, para o PDF sem compressão.
pub fn rgb_bytes(d: &Dib) -> Vec<u8> { d.pixels().chunks_exact(4).flat_map(|p| { let w = 255 - p[3]; [p[2].wrapping_add(w), p[1].wrapping_add(w), p[0].wrapping_add(w)] }).collect() }

/// PDF mínimo: uma imagem por página.
pub struct PdfWriter { out: Vec<u8>, offs: Vec<usize>, pages: Vec<usize> }
impl Default for PdfWriter { fn default() -> Self { Self::new() } }
impl PdfWriter {
    pub fn new() -> Self { Self { out: b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec(), offs: vec![0, 0], pages: vec![] } } // 1 = catálogo, 2 = páginas (escritos no fim)
    fn put(&mut self, s: impl AsRef<[u8]>) { self.out.extend_from_slice(s.as_ref()); }
    fn new_obj(&mut self) -> usize { self.offs.push(self.out.len()); let id = self.offs.len(); self.put(format!("{id} 0 obj\n")); id }
    /// Tamanho da página em pontos (1/72 pol). `jpeg` = false: RGB sem compressão.
    pub fn add_image_page(&mut self, data: &[u8], w: u32, h: u32, pt_w: f64, pt_h: f64, jpeg: bool) {
        let img = self.new_obj();
        self.put(format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 {}/Length {} >>\nstream\n",
            if jpeg { "/Filter /DCTDecode " } else { "" }, data.len()));
        self.put(data);
        self.put("\nendstream\nendobj\n");
        let content = format!("q {pt_w:.2} 0 0 {pt_h:.2} 0 0 cm /Im0 Do Q");
        let cnt = self.new_obj();
        self.put(format!("<< /Length {} >>\nstream\n{content}\nendstream\nendobj\n", content.len()));
        let page = self.new_obj();
        self.put(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pt_w:.2} {pt_h:.2}] /Resources << /XObject << /Im0 {img} 0 R >> >> /Contents {cnt} 0 R >>\nendobj\n"));
        self.pages.push(page);
    }
    pub fn page_count(&self) -> usize { self.pages.len() }
    pub fn finish(mut self) -> Vec<u8> {
        self.offs[0] = self.out.len();
        self.put("1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        self.offs[1] = self.out.len();
        let kids: String = self.pages.iter().map(|p| format!("{p} 0 R ")).collect();
        self.put(format!("2 0 obj\n<< /Type /Pages /Count {} /Kids [{kids}] >>\nendobj\n", self.pages.len()));
        let (xref, n) = (self.out.len(), self.offs.len() + 1);
        let rows: String = self.offs.iter().map(|o| format!("{o:010} 00000 n \n")).collect();
        self.put(format!("xref\n0 {n}\n0000000000 65535 f \n{rows}trailer\n<< /Size {n} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"));
        self.out
    }
    pub fn save(self, path: &Path) -> Res<()> { ops::write_new(path, &self.finish()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_de_imagens() {
        let mut p = PdfWriter::new();
        p.add_image_page(&[1, 2, 3], 1, 1, 72.0, 36.5, false);
        p.add_image_page(&[0xFF, 0xD8], 1, 1, 10.0, 10.0, true);
        assert_eq!(p.page_count(), 2);
        let b = p.finish();
        let find = |s: &str| b.windows(s.len()).position(|w| w == s.as_bytes());
        // a tabela aponta para o começo de cada objeto
        let t = String::from_utf8_lossy(&b[find("xref\n").unwrap()..]).into_owned();
        for (i, l) in t.lines().skip(3).take(8).enumerate() {
            let at: usize = l[..10].parse().unwrap();
            assert!(b[at..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "objeto {}", i + 1);
        }
        assert!(find("/MediaBox [0 0 72.00 36.50]").is_some() && find("/Count 2 /Kids [5 0 R 8 0 R ]").is_some());
    }
    #[test]
    fn tamanhos_e_alfa() {
        let mut i = Info { w: 800, h: 20000, ..Default::default() };
        assert_eq!((export_size(&i), target_size(&i, 72)), (16384, 16384));
        i.note = "x".into();
        assert_eq!(export_size(&i), 4096);
        (i.page_wmm, i.page_hmm) = (210.0, 297.0);
        assert_eq!((target_size(&i, 72), target_size(&i, 300), target_size(&i, 1)), (842, 3508, 256));
        let mut d = Dib::new(2, 1).unwrap();
        d.pixels_mut().copy_from_slice(&[10, 20, 30, 0, 1, 2, 3, 0]);
        assert!(!prepare_alpha(&mut d) && d.pixels()[3] == 255);
        d.pixels_mut().copy_from_slice(&[255, 100, 0, 128, 0, 0, 0, 0]);
        assert!(prepare_alpha(&mut d));
        assert_eq!(d.pixels(), [128, 50, 0, 128, 0, 0, 0, 0]);
        assert_eq!(rgb_bytes(&d), [127, 177, 255, 255, 255, 255]);
    }
}
