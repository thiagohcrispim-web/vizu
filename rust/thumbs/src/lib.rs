//! DesignThumbs.dll - miniaturas e painel de visualização (Alt+P) do Explorer. Fonte: DesignThumbs.cpp. Dono: D.
//! Aqui: fábricas, registro e o provedor de miniaturas. O painel fica em preview.rs.
//! Roda dentro do Explorer e do prevhost: nenhum panic pode sair daqui.
mod preview;
use std::{panic::{catch_unwind, AssertUnwindSafe}, sync::atomic::{AtomicIsize, Ordering::SeqCst}, cell::RefCell};
use vizu_core::{formats, reg::{set_str_at, str_at, HKEY_CURRENT_USER}, text::{ext_of, from_wide, hs}};
use windows::{core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT, HSTRING}, Win32::{Foundation::*, Graphics::Gdi::HBITMAP,
    System::{Com::*, LibraryLoader::*, Ole::SELFREG_E_CLASS, Registry::*}, UI::Shell::{*, PropertiesSystem::*}}};
use std::{ffi::c_void, path::Path};

const THUMBS: GUID = GUID::from_u128(0x9E85547E_13C6_4C5E_95CC_990C74D9BB3F);
const PREVIEW: GUID = GUID::from_u128(0x1188292A_70AB_412A_9C9D_E92625F45DCB);
const THUMBS_ID: &str = "{9E85547E-13C6-4C5E-95CC-990C74D9BB3F}";
const PREVIEW_ID: &str = "{1188292A-70AB-412A-9C9D-E92625F45DCB}";

/// Objetos vivos: a DLL só sai da memória com zero.
static ALIVE: AtomicIsize = AtomicIsize::new(0);
struct Alive;
impl Alive { fn new() -> Self { ALIVE.fetch_add(1, SeqCst); Self } }
impl Drop for Alive { fn drop(&mut self) { ALIVE.fetch_sub(1, SeqCst); } }

/// Panic vira erro do COM.
fn guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> { catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(E_FAIL.into())) }

/// A extensão ajuda a reconhecer RAW de câmera (TIFF por dentro).
fn stream_ext(s: &IStream) -> String {
    unsafe {
        let mut st = STATSTG::default();
        if s.Stat(&mut st, STATFLAG_DEFAULT).is_err() || st.pwcsName.is_null() { return String::new(); }
        let e = ext_of(Path::new(&from_wide(st.pwcsName.as_wide())));
        CoTaskMemFree(Some(st.pwcsName.0 as _));
        e
    }
}

#[implement(IThumbnailProvider, IInitializeWithStream)]
struct Provider { stream: RefCell<Option<IStream>>, _alive: Alive }
impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, s: Ref<IStream>, _mode: u32) -> Result<()> {
        if self.stream.borrow().is_some() { return Err(HRESULT::from_win32(ERROR_ALREADY_INITIALIZED.0).into()); }
        *self.stream.borrow_mut() = Some(s.ok()?.clone());
        Ok(())
    }
}
impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(&self, cx: u32, bmp: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        guard(|| {
            let s = self.stream.borrow().clone().ok_or(E_UNEXPECTED)?;
            let r = formats::render(&s, &stream_ext(&s), cx, 0, false).map_err(|e| windows::core::Error::from(e.hresult()))?;
            unsafe { *alpha = if r.alpha { WTSAT_ARGB } else { WTSAT_RGB }; *bmp = r.dib.into_raw(); }
            Ok(())
        })
    }
}

#[implement(IClassFactory)]
struct Factory { clsid: GUID }
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        unsafe { *out = std::ptr::null_mut(); }
        if outer.is_some() { return Err(CLASS_E_NOAGGREGATION.into()); }
        guard(|| {
            let p: IUnknown = if self.clsid == PREVIEW { preview::Preview::new().into() } else { Provider { stream: RefCell::new(None), _alive: Alive::new() }.into() };
            unsafe { p.query(iid, out) }.ok()
        })
    }
    fn LockServer(&self, lock: BOOL) -> Result<()> { ALIVE.fetch_add(if lock.as_bool() { 1 } else { -1 }, SeqCst); Ok(()) }
}

// ---------- o que a DLL exporta ----------
/// # Safety
/// Chamada pelo COM, com ponteiros válidos.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(clsid: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    *out = std::ptr::null_mut();
    let clsid = *clsid;
    if clsid != THUMBS && clsid != PREVIEW { return CLASS_E_CLASSNOTAVAILABLE; }
    let f: IClassFactory = Factory { clsid }.into();
    f.query(iid, out)
}
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT { if ALIVE.load(SeqCst) == 0 { S_OK } else { S_FALSE } }

const THUMB_KEY: &str = r"\ShellEx\{e357fccd-a995-4576-b01f-234630154e96}";
const PREVIEW_KEY: &str = r"\ShellEx\{8895b1c6-b41f-4c1c-a562-0d564250836f}";
const HANDLERS: &str = r"Software\Microsoft\Windows\CurrentVersion\PreviewHandlers";
const PREVHOST: &str = "{6d2b5079-2f0b-48dd-ab7f-97cec514d30b}"; // prevhost.exe 64 bits
fn class_key(id: &str) -> String { format!(r"Software\Classes\CLSID\{id}") }
fn set(key: &str, name: &str, v: &str) -> bool { set_str_at(HKEY_CURRENT_USER, key, name, v) }
fn changed() { unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None); } }

/// A própria DLL, não o programa que a carregou.
fn my_module() -> Option<HMODULE> {
    let mut m = HMODULE::default();
    unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, windows::core::PCWSTR(DllCanUnloadNow as *const () as _), &mut m) }.ok()?;
    Some(m)
}
fn my_path() -> Option<String> {
    let mut b = [0u16; 260];
    (unsafe { GetModuleFileNameW(my_module(), &mut b) } > 0).then(|| from_wide(&b))
}
/// Registro por usuário (HKCU): instala sem administrador.
fn register() -> Option<()> {
    let path = my_path()?;
    for (id, name) in [(THUMBS_ID, "Vizu Thumbnail Provider"), (PREVIEW_ID, "Vizu Preview Handler")] {
        let (k, server) = (class_key(id), format!(r"{}\InprocServer32", class_key(id)));
        (set(&k, "", name) && set(&server, "", &path) && set(&server, "ThreadingModel", "Apartment")).then_some(())?;
    }
    set(&class_key(PREVIEW_ID), "AppID", PREVHOST);
    set(&class_key(PREVIEW_ID), "DisplayName", "Vizu");
    set(HANDLERS, PREVIEW_ID, "Vizu Preview Handler");
    for e in formats::EXTENSIONS {
        (set(&format!(r"Software\Classes\{e}{THUMB_KEY}"), "", THUMBS_ID) && set(&format!(r"Software\Classes\{e}{PREVIEW_KEY}"), "", PREVIEW_ID)).then_some(())?;
    }
    for e in formats::PREVIEW_ONLY { set(&format!(r"Software\Classes\{e}{PREVIEW_KEY}"), "", PREVIEW_ID); } // PDF e fontes: só o painel
    changed();
    Some(())
}
/// Só tira o que é nosso: outro programa pode ter assumido a extensão.
fn unregister() {
    unsafe {
        for id in [THUMBS_ID, PREVIEW_ID] { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &hs(&class_key(id))); }
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &hs(HANDLERS), &hs(PREVIEW_ID));
        let drop_ours = |key: String, id: &str| if str_at(HKEY_CURRENT_USER, &key, "", 64).is_some_and(|v| v.eq_ignore_ascii_case(id)) { let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key)); };
        for e in formats::EXTENSIONS { drop_ours(format!(r"Software\Classes\{e}{THUMB_KEY}"), THUMBS_ID); }
        for e in formats::EXTENSIONS.iter().chain(formats::PREVIEW_ONLY) { drop_ours(format!(r"Software\Classes\{e}{PREVIEW_KEY}"), PREVIEW_ID); }
    }
    changed();
}
#[no_mangle]
pub extern "system" fn DllRegisterServer() -> HRESULT { match catch_unwind(register) { Ok(Some(())) => S_OK, _ => SELFREG_E_CLASS } }
#[no_mangle]
pub extern "system" fn DllUnregisterServer() -> HRESULT { match catch_unwind(unregister) { Ok(()) => S_OK, Err(_) => E_FAIL } }

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::{IObjectWithSite, IOleWindow};
    fn factory(id: &GUID) -> IClassFactory { unsafe { let mut p = std::ptr::null_mut(); DllGetClassObject(id, &IClassFactory::IID, &mut p).ok().unwrap(); IClassFactory::from_raw(p) } }
    #[test]
    fn com_e_registro() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        // registro: grava, não apaga o que é dos outros
        assert_eq!(DllRegisterServer(), S_OK);
        let psd = format!(r"Software\Classes\.psd{THUMB_KEY}");
        let svg = format!(r"Software\Classes\.svg{THUMB_KEY}");
        assert_eq!(str_at(HKEY_CURRENT_USER, &psd, "", 64).as_deref(), Some(THUMBS_ID));
        set(&svg, "", "{outro}");
        assert_eq!(DllUnregisterServer(), S_OK);
        assert_eq!((str_at(HKEY_CURRENT_USER, &psd, "", 64), str_at(HKEY_CURRENT_USER, &svg, "", 64).as_deref()), (None, Some("{outro}")));
        assert_eq!(str_at(HKEY_CURRENT_USER, &class_key(THUMBS_ID), "", 64), None);
        // COM: contagem de objetos e erros claros
        let mut p = std::ptr::null_mut();
        assert_eq!(unsafe { DllGetClassObject(&GUID::zeroed(), &IUnknown::IID, &mut p) }, CLASS_E_CLASSNOTAVAILABLE);
        let t: IThumbnailProvider = unsafe { factory(&THUMBS).CreateInstance(None) }.unwrap();
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        let (mut b, mut a) = (HBITMAP::default(), WTS_ALPHATYPE::default());
        assert_eq!(unsafe { t.GetThumbnail(64, &mut b, &mut a) }.unwrap_err().code(), E_UNEXPECTED); // sem Initialize
        let i: IInitializeWithStream = t.cast().unwrap();
        let s = unsafe { SHCreateMemStream(Some(b"x")) }.unwrap();
        unsafe { i.Initialize(&s, 0) }.unwrap();
        assert!(unsafe { i.Initialize(&s, 0) }.is_err());
        assert!(unsafe { t.GetThumbnail(64, &mut b, &mut a) }.is_err() && b.is_invalid());
        drop((t, i));
        assert_eq!(DllCanUnloadNow(), S_OK);
        // painel: as cinco interfaces, sem imagem dá erro e nada fica para trás
        let v: IPreviewHandler = unsafe { factory(&PREVIEW).CreateInstance(None) }.unwrap();
        assert_eq!(DllCanUnloadNow(), S_FALSE);
        let (site, wnd) = (v.cast::<IObjectWithSite>().unwrap(), v.cast::<IOleWindow>().unwrap());
        assert!(v.cast::<IPreviewHandlerVisuals>().is_ok() && v.cast::<IInitializeWithStream>().is_ok() && unsafe { wnd.GetWindow() }.is_err());
        unsafe {
            site.SetSite(&s).unwrap();
            assert!(site.GetSite::<IStream>().is_ok());
            site.SetSite(None).unwrap();
            assert!(site.GetSite::<IStream>().is_err());
            assert_eq!((Interface::vtable(&v).SetFocus)(v.as_raw()), S_FALSE);
            v.cast::<IInitializeWithStream>().unwrap().Initialize(&s, 0).unwrap();
            assert!(v.DoPreview().is_err());
            v.Unload().unwrap();
        }
        drop((v, site, wnd));
        assert_eq!(DllCanUnloadNow(), S_OK);
    }
    /// Miniaturas de verdade pelo COM, como o Explorer faz; arquivo cortado ou estragado dá erro, nunca derruba o processo.
    #[test]
    fn miniaturas() {
        let thumb = |data: &[u8], want: u32| unsafe {
            let t: IThumbnailProvider = factory(&THUMBS).CreateInstance(None).unwrap();
            t.cast::<IInitializeWithStream>().unwrap().Initialize(&SHCreateMemStream(Some(data)).unwrap(), 0).unwrap();
            let (mut b, mut a) = (HBITMAP::default(), WTS_ALPHATYPE::default());
            t.GetThumbnail(want, &mut b, &mut a).ok()?;
            let d = vizu_core::dib::Dib::from_bitmap(b).unwrap();
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(b.into());
            Some(d)
        };
        let com = vizu_core::win::Com::sta();
        let cdr = include_bytes!("../../../tests/fixtures/fdo65220-2.cdr").as_slice();
        let d = thumb(cdr, 96).expect("CDR");
        assert!(d.w.max(d.ht) <= 96 && d.w.min(d.ht) > 8, "{d:?}");
        assert!(d.pixels().chunks_exact(4).any(|p| p != &d.pixels()[..4])); // não saiu em branco
        for bad in [cdr, include_bytes!("../../../tests/fixtures/EDB-35217-1.cdr")] {
            for k in 0..12 {
                let mut v = bad[..bad.len() * (k + 1) / 12].to_vec();
                for i in (k * 37..v.len()).step_by(997) { v[i] ^= 0x5A; }
                let _ = thumb(&v, 64);
            }
        }
        assert_eq!(DllCanUnloadNow(), S_OK);
        drop(com);
    }
}
