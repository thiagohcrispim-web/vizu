// canvas.rs - desenho Direct2D em bitmap de memória (miniaturas, folhas de cores, widgets em camada). Precisa de COM na thread.
use crate::{dib::Dib, diag_hr, error::{Error, Res}, ui::{d2d, target_props}};
use windows::{core::GUID, Win32::{Graphics::{Direct2D::*, Imaging::*}, System::Com::*}};

/// Factory do WIC. Um por chamada: é barato e não prende objeto de COM a uma thread.
pub fn wic() -> windows::core::Result<IWICImagingFactory> { unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) } }
pub const PBGRA32: GUID = GUID_WICPixelFormat32bppPBGRA;

pub struct Canvas { pub rt: ID2D1RenderTarget, bmp: IWICBitmap, pub w: u32, pub h: u32 }
impl Canvas {
    pub fn new(w: u32, h: u32) -> Res<Self> {
        unsafe {
            let bmp = wic()?.CreateBitmap(w, h, &PBGRA32, WICBitmapCacheOnLoad)?;
            let rt = d2d()?.CreateWicBitmapRenderTarget(&bmp, &target_props(D2D1_RENDER_TARGET_TYPE_SOFTWARE))?;
            rt.BeginDraw();
            Ok(Self { rt, bmp, w, h })
        }
    }
    pub fn finish(self) -> Res<Dib> {
        unsafe {
            if let Err(e) = self.rt.EndDraw(None, None) { diag_hr!("desenho falhou (relógio/widget)", e); return Err(e.into()); }
            let mut d = Dib::new(self.w, self.h).ok_or_else(|| Error::msg("sem memória"))?;
            let stride = d.stride() as u32;
            self.bmp.CopyPixels(std::ptr::null(), stride, d.pixels_mut())?;
            Ok(d)
        }
    }
}
