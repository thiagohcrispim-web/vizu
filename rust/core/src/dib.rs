// dib.rs - bitmap de 32 bits (BGRA pré-multiplicado, linha de cima primeiro) que se apaga sozinho.
// É o formato que todo o programa troca entre conversor, prévia, miniaturas e janelas.
use windows::Win32::{Foundation::*, Graphics::Gdi::*};

pub struct Dib { h: HBITMAP, bits: *mut u8, pub w: u32, pub ht: u32 }
// Um dono por vez; o GDI aceita usar o mesmo HBITMAP em outra thread.
unsafe impl Send for Dib {}

impl Dib {
    /// Zerado (transparente). None sem memória ou com tamanho zero.
    pub fn new(w: u32, h: u32) -> Option<Self> {
        if w == 0 || h == 0 || w as u64 * h as u64 * 4 > i32::MAX as u64 { return None; }
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let b = unsafe { CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
        (!bits.is_null()).then_some(Self { h: b, bits: bits as _, w, ht: h })
    }
    /// Copia qualquer HBITMAP (miniatura do shell, área de transferência) para este formato. Não toma posse do original.
    pub fn from_bitmap(src: HBITMAP) -> Option<Self> {
        unsafe {
            let mut bm = BITMAP::default();
            if GetObjectW(src.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _)) == 0 { return None; }
            let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
            let mut d = Self::new(w as u32, h as u32)?;
            let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let dc = GetDC(None);
            let ok = GetDIBits(dc, src, 0, h as u32, Some(d.bits as _), &mut bi, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            if ok == 0 { return None; }
            if bm.bmBitsPixel < 32 { for p in d.pixels_mut().chunks_exact_mut(4) { p[3] = 255; } }
            Some(d)
        }
    }
    pub fn handle(&self) -> HBITMAP { self.h }
    pub fn stride(&self) -> usize { self.w as usize * 4 }
    pub fn pixels(&self) -> &[u8] { unsafe { let _ = GdiFlush(); std::slice::from_raw_parts(self.bits, self.stride() * self.ht as usize) } }
    pub fn pixels_mut(&mut self) -> &mut [u8] { unsafe { let _ = GdiFlush(); std::slice::from_raw_parts_mut(self.bits, self.stride() * self.ht as usize) } }
    /// Entrega o HBITMAP a quem vai apagá-lo (IThumbnailProvider, área de transferência).
    pub fn into_raw(self) -> HBITMAP { let h = self.h; std::mem::forget(self); h }
    pub fn try_clone(&self) -> Option<Self> { let mut d = Self::new(self.w, self.ht)?; d.pixels_mut().copy_from_slice(self.pixels()); Some(d) }
    pub fn size(&self) -> SIZE { SIZE { cx: self.w as i32, cy: self.ht as i32 } }
}
impl Drop for Dib { fn drop(&mut self) { unsafe { let _ = DeleteObject(self.h.into()); } } }
impl std::fmt::Debug for Dib { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "Dib({}x{})", self.w, self.ht) } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixels_e_copia() {
        assert!(Dib::new(0, 5).is_none() && Dib::new(60000, 60000).is_none());
        let mut d = Dib::new(3, 2).unwrap();
        assert_eq!(d.pixels(), [0u8; 24]);
        d.pixels_mut()[..4].copy_from_slice(&[1, 2, 3, 4]);
        let c = Dib::from_bitmap(d.handle()).unwrap();
        assert_eq!((c.w, c.ht, &c.pixels()[..8]), (3, 2, &[1, 2, 3, 4, 0, 0, 0, 0][..]));
        assert_eq!(d.try_clone().unwrap().pixels(), d.pixels());
        let raw = d.into_raw();
        assert!(unsafe { DeleteObject(raw.into()) }.as_bool());
    }
}
