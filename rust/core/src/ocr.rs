//! Leitura de texto com o OCR nativo do Windows 10/11 (Windows.Media.Ocr), sem internet e sem instalar nada.
use crate::{error::{Error, Res}, i18n::t, pdf::wait_op};
use windows::{core::{Interface, HSTRING}, Graphics::Imaging::*, Media::Ocr::OcrEngine, Win32::System::WinRT::IMemoryBufferByteAccess};

/// Linha com a caixa em pixels da imagem (união das caixas das palavras).
#[derive(Debug, Clone, PartialEq)]
pub struct LineBox { pub text: String, pub x0: f32, pub y0: f32, pub x1: f32, pub y1: f32 }
#[derive(Debug, Clone, Default)]
pub struct Read { pub text: String, pub lang: String, pub lines: Vec<LineBox> }

/// Nomes dos idiomas que o OCR do Windows sabe ler neste PC.
pub fn languages() -> Res<Vec<String>> {
    Ok(OcrEngine::AvailableRecognizerLanguages()?.into_iter().filter_map(|l| Some(l.DisplayName().ok()?.to_string_lossy())).collect())
}

/// Copia os pixels para um SoftwareBitmap BGRA.
fn bitmap(bgra: &[u8], w: u32, h: u32, stride: usize) -> windows::core::Result<SoftwareBitmap> {
    let bmp = SoftwareBitmap::Create(BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
    let buf = bmp.LockBuffer(BitmapBufferAccessMode::Write)?;
    let pd = buf.GetPlaneDescription(0)?;
    let mem = buf.CreateReference()?;
    unsafe {
        let (mut p, mut cap) = (std::ptr::null_mut(), 0);
        mem.cast::<IMemoryBufferByteAccess>()?.GetBuffer(&mut p, &mut cap)?;
        if !p.is_null() {
            let dst = std::slice::from_raw_parts_mut(p, cap as usize);
            let row = w as usize * 4;
            for (y, s) in bgra.chunks(stride).take(h as usize).enumerate() {
                let at = pd.StartIndex.max(0) as usize + y * pd.Stride.max(0) as usize;
                let (Some(d), Some(s)) = (dst.get_mut(at..at + row), s.get(..row)) else { break };
                d.copy_from_slice(s);
            }
        }
    }
    mem.Close()?;
    buf.Close()?;
    Ok(bmp)
}

/// Junta mais uma linha. Sem `keep`, hífen no fim une a palavra que continua em minúscula ("infor-" + "mação"); senão, espaço.
fn push_line(text: &mut String, line: &str, keep: bool) {
    if !text.is_empty() {
        let mut back = text.chars().rev();
        if !keep && back.next() == Some('-') && back.next().is_some_and(char::is_alphabetic) && line.starts_with(char::is_lowercase) { text.pop(); }
        else { text.push_str(if keep { "\r\n" } else { " " }); }
    }
    text.push_str(line);
}

/// BGRA de cima para baixo. `keep_lines`: mantém as quebras de linha. Rode fora da thread da janela.
pub fn recognize(bgra: &[u8], w: u32, h: u32, stride: usize, keep_lines: bool) -> Res<Read> {
    if w == 0 || h == 0 || i32::try_from(w).is_err() || i32::try_from(h).is_err() || stride < w as usize * 4 || bgra.len() < stride * (h as usize - 1) + w as usize * 4 {
        return Err(Error::msg(t("imagem inválida", "invalid image", "imagen no válida")));
    }
    let eng = OcrEngine::TryCreateFromUserProfileLanguages()?; // sem idioma de OCR instalado: erro
    let mut r = Read { lang: eng.RecognizerLanguage().and_then(|l| l.LanguageTag()).as_ref().map(HSTRING::to_string_lossy).unwrap_or_default(), ..Default::default() };
    let res = wait_op!(eng.RecognizeAsync(&bitmap(bgra, w, h, stride)?)?, 15)?;
    for l in res.Lines()? {
        let Ok(text) = l.Text().map(|t| t.to_string_lossy()) else { continue };
        push_line(&mut r.text, &text, keep_lines);
        let mut b = LineBox { text, x0: 1e9, y0: 1e9, x1: -1e9, y1: -1e9 };
        for q in l.Words().into_iter().flatten().filter_map(|w| w.BoundingRect().ok()) {
            (b.x0, b.y0) = (b.x0.min(q.X), b.y0.min(q.Y));
            (b.x1, b.y1) = (b.x1.max(q.X + q.Width), b.y1.max(q.Y + q.Height));
        }
        if b.x1 > b.x0 && b.y1 > b.y0 { r.lines.push(b); }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn junta_linhas() {
        let go = |l: &[&str], keep| { let mut s = String::new(); l.iter().for_each(|l| push_line(&mut s, l, keep)); s };
        assert_eq!(go(&["infor-", "mação de", "São-", "Paulo", "3-", "a"], false), "informação de São- Paulo 3- a");
        assert_eq!(go(&["infor-", "mação"], true), "infor-\r\nmação");
    }
    #[test]
    fn sem_travar() { // o wine não tem OCR: aqui só se cobra que não trave nem finja que leu
        assert!(recognize(&[0; 16], 4, 4, 16, true).is_err() && recognize(&[], 0, 0, 0, true).is_err());
        match recognize(&[255; 64 * 64 * 4], 64, 64, 256, true) { Ok(r) => assert!(r.text.is_empty()), Err(e) => eprintln!("OCR não testado aqui: {e}") }
        if let Err(e) = languages() { eprintln!("idiomas de OCR não testados aqui: {e}"); }
    }
}
