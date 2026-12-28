//! Páginas de PDF (e .ai, que é PDF por dentro) com o leitor nativo do Windows (Windows.Data.Pdf).
use crate::{dib::Dib, error::{Error, Res}, formats::{raster::decode_wic, read_head, unreadable}, text::data_path};
use std::{fs, io::Write, time::{Duration, Instant}};
use windows::{core::{Interface, Result, HRESULT}, Data::Pdf::*, Foundation::Size, Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream}, Win32::{
    Foundation::E_ABORT, System::{Com::IStream, SystemInformation::GetLocalTime, WinRT::*}, UI::{Shell::SHCreateMemStream, WindowsAndMessaging::*}}, UI::Color};

/// Espera uma operação do WinRT: `status` devolve 0 iniciada, 1 pronta, 2 cancelada, 3 erro. Processa mensagens enquanto
/// isso: o leitor pode precisar chamar de volta esta thread (STA) e, sem isso, tudo travaria até o limite.
pub(crate) fn wait_status(status: impl Fn() -> Result<i32>, code: impl Fn() -> Result<HRESULT>, cancel: impl Fn() -> Result<()>, limit: Duration) -> Result<()> {
    let start = Instant::now();
    loop {
        match status()? {
            0 if start.elapsed() > limit => { let _ = cancel(); return Err(E_ABORT.into()); }
            0 => {}
            1 => return Ok(()),
            3 => return Err(code()?.into()),
            _ => return Err(E_ABORT.into()),
        }
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
            MsgWaitForMultipleObjects(None, false, 4, QS_ALLINPUT);
        }
    }
}
/// `wait_op!(operação, segundos)`: espera e devolve o resultado dela.
macro_rules! wait_op {
    ($op:expr, $secs:expr) => {{
        let op = $op;
        $crate::pdf::wait_status(|| op.Status().map(|s| s.0), || op.ErrorCode(), || op.Cancel(), std::time::Duration::from_secs($secs)).and_then(|_| op.GetResults())
    }};
}
pub(crate) use wait_op;

/// Falhas em %LOCALAPPDATA%\DesignThumbs\pdf.log (para diagnóstico; recomeça ao passar de 1 MB).
fn log<T>(step: &str, r: Result<T>) -> Result<T> {
    if let (Err(e), Some(p)) = (&r, data_path("pdf.log")) {
        if p.metadata().is_ok_and(|m| m.len() > 1 << 20) { let _ = fs::remove_file(&p); }
        let t = unsafe { GetLocalTime() };
        if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).open(p) {
            let _ = write!(f, "{:02}/{:02} {:02}:{:02}:{:02}  {step}  hr=0x{:08X}\r\n", t.wDay, t.wMonth, t.wHour, t.wMinute, t.wSecond, e.code().0 as u32);
        }
    }
    r
}

pub struct Document(PdfDocument);
impl Document {
    /// Copia o arquivo para a memória: o stream do Explorer só pode ser lido pela thread que o abriu, e o leitor de PDF lê em outra.
    pub fn open(s: &IStream) -> Res<Self> {
        let size = crate::formats::stream_size(s);
        if size > 512 << 20 { return Err(unreadable()); }
        let b = read_head(s, size).ok_or_else(unreadable)?;
        let mem = unsafe { SHCreateMemStream(Some(&b)) }.ok_or_else(unreadable)?;
        let ras: IRandomAccessStream = log("CreateRandomAccessStreamOverStream", unsafe { CreateRandomAccessStreamOverStream(&mem, BSOS_DEFAULT) })?;
        let op = log("LoadFromStreamAsync", PdfDocument::LoadFromStreamAsync(&ras))?;
        Ok(Self(log("LoadFromStreamAsync (espera)", wait_op!(op, 10))?))
    }
    pub fn pages(&self) -> u32 { self.0.PageCount().unwrap_or(0) }
    /// Em 1/96 de polegada.
    pub fn page_size(&self, i: u32) -> Res<(f32, f32)> { let s = self.0.GetPage(i)?.Size()?; Ok((s.Width, s.Height)) }
    /// A página sobre fundo branco, com o lado maior = cx.
    fn render(&self, i: u32, cx: u32) -> Res<Dib> {
        let page = log("preparar renderização da página", self.0.GetPage(i))?;
        let Size { Width: w, Height: h } = page.Size()?;
        if !(w > 0.0 && h > 0.0) { return Err(unreadable()); }
        let wide = w >= h;
        let other = |a: f32, b: f32| (cx as f32 * a / b + 1.0) as u32;
        let prepare = || {
            let o = PdfPageRenderOptions::new()?;
            o.SetDestinationWidth(if wide { cx } else { other(w, h) })?;
            o.SetDestinationHeight(if wide { other(h, w) } else { cx })?;
            o.SetBackgroundColor(Color { A: 255, R: 255, G: 255, B: 255 })?;
            Ok((o, InMemoryRandomAccessStream::new()?.cast::<IRandomAccessStream>()?))
        };
        let (opt, mem) = log("preparar renderização da página", prepare())?;
        let op = log("RenderWithOptionsToStreamAsync", page.RenderWithOptionsToStreamAsync(&mem, &opt))?;
        log("RenderWithOptionsToStreamAsync (espera)", wait_op!(op, 10))?;
        let png: IStream = log("CreateStreamOverRandomAccessStream", unsafe { CreateStreamOverRandomAccessStream(&mem) })?;
        Ok(decode_wic(&read_head(&png, 256 << 20).ok_or_else(unreadable)?, cx, 1)?.0)
    }
}

/// Página `page` (de 0) com lado maior até `cx`, e o total de páginas.
pub fn render(s: &IStream, cx: u32, page: u32) -> Res<(Dib, u32)> {
    let d = Document::open(s)?;
    let n = d.pages();
    if n == 0 { return Err::<_, Error>(unreadable()); }
    Ok((d.render(page.min(n - 1), cx)?, n))
}
