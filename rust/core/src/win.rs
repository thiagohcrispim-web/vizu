// win.rs - ajudantes pequenos e seguros sobre o Win32: COM, handles, relógio, funções opcionais de DLL e aviso entre threads.
use std::{ffi::c_void, marker::PhantomData, path::Path};
use windows::{core::{Result, PCSTR}, Win32::{
    Foundation::*, Graphics::Gdi::*, System::{Com::*, LibraryLoader::*, Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS}, Performance::*, Threading::*},
    UI::{Shell::SHCreateStreamOnFileEx, WindowsAndMessaging::*}}};
use crate::text::{hp, hs};

pub fn qpc() -> i64 { let mut c = 0; unsafe { let _ = QueryPerformanceCounter(&mut c); } c }
/// Milissegundos do relógio de precisão (NowMs).
pub fn now_ms() -> f64 {
    static F: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let f = *F.get_or_init(|| { let mut f = 0; unsafe { let _ = QueryPerformanceFrequency(&mut f); } f.max(1) as f64 });
    qpc() as f64 * 1000.0 / f
}

/// COM ligado enquanto este valor existir. Um por thread; não atravessa threads.
pub struct Com { on: bool, first: bool, _here: PhantomData<*const ()> }
impl Com {
    /// Thread com janela: shell, arrastar e soltar, WIC (COINIT_APARTMENTTHREADED).
    pub fn sta() -> Self { Self::init(COINIT_APARTMENTTHREADED) }
    /// Thread de trabalho com APIs WinRT (OCR, captura).
    pub fn mta() -> Self { Self::init(COINIT_MULTITHREADED) }
    fn init(k: COINIT) -> Self { let r = unsafe { CoInitializeEx(None, k) }; Self { on: r.is_ok(), first: r == S_OK, _here: PhantomData } }
}
impl Drop for Com {
    fn drop(&mut self) {
        // O último da thread solta o Direct2D e o DirectWrite aqui: no fim da thread o Windows segura a trava das DLLs, e o wine trava.
        if self.first { crate::ui::release_thread(); crate::fonts::release_thread(); }
        if self.on { unsafe { CoUninitialize() } }
    }
}

/// HANDLE que se fecha sozinho.
pub struct Handle(HANDLE);
impl Handle {
    pub fn new(h: HANDLE) -> Option<Self> { (!h.is_invalid() && h != INVALID_HANDLE_VALUE).then_some(Self(h)) }
    pub fn raw(&self) -> HANDLE { self.0 }
}
impl Drop for Handle { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

/// Função que pode não existir neste Windows (DLL já carregada ou de System32). `F` é um `unsafe extern "system" fn(...)`.
pub fn proc<F: Copy>(dll: &str, name: PCSTR) -> Option<F> {
    assert_eq!(size_of::<F>(), size_of::<usize>());
    unsafe {
        let n = hs(dll);
        let m = GetModuleHandleW(&n).or_else(|_| LoadLibraryExW(&n, None, LOAD_LIBRARY_SEARCH_SYSTEM32)).ok()?;
        GetProcAddress(m, name).map(|p| std::mem::transmute_copy(&p))
    }
}

/// Recurso RCDATA do próprio executável (fontes, pdfium, imagens).
pub fn resource(id: u16) -> Option<&'static [u8]> { resource_of(None, id) }
pub fn resource_of(m: Option<HMODULE>, id: u16) -> Option<&'static [u8]> {
    unsafe {
        let r = FindResourceW(m, windows::core::PCWSTR(id as usize as _), windows::core::PCWSTR(10 as _) /* RT_RCDATA */);
        if r.is_invalid() { return None; }
        let p = LockResource(LoadResource(m, r).ok()?) as *const u8;
        (!p.is_null()).then(|| std::slice::from_raw_parts(p, SizeofResource(m, r) as usize))
    }
}

/// IStream só de leitura sobre um arquivo, sem travar quem o tem aberto.
pub fn open_stream(p: &Path) -> Result<IStream> { unsafe { SHCreateStreamOnFileEx(&hp(p), (STGM_READ | STGM_SHARE_DENY_NONE).0, 0, false, None) } }

/// Libera memória depois de trabalho pesado: compacta o heap e reduz o working set.
pub fn trim_memory() {
    unsafe {
        if let Ok(h) = GetProcessHeap() { HeapCompact(h, HEAP_FLAGS(0)); }
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}
pub fn font_installed(name: &str) -> bool {
    unsafe extern "system" fn found(_: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, p: LPARAM) -> i32 { *(p.0 as *mut bool) = true; 0 }
    let mut lf = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
    for (d, c) in lf.lfFaceName[..31].iter_mut().zip(name.encode_utf16()) { *d = c; }
    let mut ok = false;
    unsafe {
        let dc = GetDC(None);
        EnumFontFamiliesExW(dc, &lf, Some(found), LPARAM(&mut ok as *mut _ as isize), 0);
        ReleaseDC(None, dc);
    }
    ok
}

/// Janela que recebe avisos de outra thread. HWND do crate não é Send; mandar mensagem de outra thread é permitido.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Target(isize);
impl Target {
    pub fn new(h: HWND) -> Self { Self(h.0 as isize) }
    pub fn hwnd(self) -> HWND { HWND(self.0 as *mut c_void) }
    pub fn post(self, msg: u32, w: usize, l: isize) -> bool { unsafe { PostMessageW(Some(self.hwnd()), msg, WPARAM(w), LPARAM(l)).is_ok() } }
    /// Entrega `v` à janela no LPARAM; ela retira com `take_box::<T>(lp)` (mesmo T!). Se a janela já fechou, `v` é solto aqui.
    pub fn post_box<T: Send + 'static>(self, msg: u32, w: usize, v: T) -> bool {
        let p = Box::into_raw(Box::new(v));
        let ok = self.post(msg, w, p as isize);
        if !ok { drop(unsafe { Box::from_raw(p) }); }
        ok
    }
}
/// # Safety
/// Só no tratamento da mensagem enviada por `post_box::<T>`, uma vez, com o mesmo T.
pub unsafe fn take_box<T>(l: LPARAM) -> Option<Box<T>> { (l.0 != 0).then(|| Box::from_raw(l.0 as *mut T)) }
