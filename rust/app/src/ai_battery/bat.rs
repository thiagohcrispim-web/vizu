// bat.rs - bateria dos aparelhos Bluetooth e dos receptores USB de 2,4 GHz, só com pedidos de LEITURA.
// O Windows guarda o nível que o aparelho Bluetooth informa numa propriedade do dispositivo. Os receptores são lidos por:
//   - HID padrão: itens Battery Strength (página 0x06, uso 0x20) ou Battery System (página 0x85, usos 0x64/0x65).
//   - Logitech HID++ 2.0 (VID 046D, relatório longo 0x11): recursos 0x1004 Unified Battery, 0x1000 Battery Status,
//     0x1001 Battery Voltage e 0x1F20 ADC (fones). Nome pelo recurso 0x0005.
// Razer, SteelSeries e outros protocolos próprios ficam de fora.
use super::FRESH;
use std::{ffi::c_void, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Mutex, OnceLock}};
use vizu_core::{error::Res, text::{eq_ignore_case, from_wide, lower}, win::{proc, Handle, Target}};
use windows::{core::{s, w, GUID, PCSTR, PCWSTR}, Win32::{Devices::{DeviceAndDriverInstallation::*, Properties::*}, Foundation::*, Storage::FileSystem::*, System::{LibraryLoader::LoadLibraryW, SystemInformation::GetTickCount64, Threading::*, IO::*}}};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device { pub name: String, pub pct: i32 }
static LIST: Mutex<Vec<Device>> = Mutex::new(vec![]);
static BUSY: AtomicBool = AtomicBool::new(false);
/// Os aparelhos da última procura, do mais fraco ao mais cheio.
pub fn devices() -> Vec<Device> { LIST.lock().unwrap_or_else(|p| p.into_inner()).clone() }
pub fn scanning() -> bool { BUSY.load(SeqCst) }
/// Procura em segundo plano; quem pediu recebe FRESH.
pub fn refresh(notify: Target) {
    if BUSY.swap(true, SeqCst) { return; }
    std::thread::spawn(move || {
        if let Ok(v) = std::panic::catch_unwind(scan) { *LIST.lock().unwrap_or_else(|p| p.into_inner()) = v; }
        BUSY.store(false, SeqCst);
        notify.post(FRESH, 0, 0);
    });
}

// ---------- hid.dll, carregada na hora: só usa as funções se todas existirem ----------
type Prep = *mut c_void;
/// HIDP_CAPS: 32 números de 16 bits.
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Caps { usage: u16, page: u16, input: u16, output: u16, feature: u16, _r: [u16; 17], _n: [u16; 2], input_values: u16, _d: [u16; 2], output_values: u16, _e: [u16; 2], feature_values: u16, _i: u16 }
/// HIDP_VALUE_CAPS. `usage` é Range.UsageMin ou NotRange.Usage: o mesmo lugar.
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct ValueCaps { page: u16, report: u8, _alias: u8, _bits: u16, link: u16, _link: [u16; 2], _flags: [u8; 6], _size: [u16; 2], _r: [u16; 5], _units: [u32; 2], min: i32, max: i32, _phys: [i32; 2], usage: u16, _rest: [u16; 7] }
#[derive(Default)]
#[repr(C)]
struct Attributes { size: u32, vendor: u16, product: u16, version: u16 }
const _: () = assert!(size_of::<Caps>() == 64 && size_of::<ValueCaps>() == 72 && size_of::<Attributes>() == 12);
type Buf = unsafe extern "system" fn(HANDLE, *mut c_void, u32) -> u8;
struct Hid {
    guid: unsafe extern "system" fn(*mut GUID),
    attributes: unsafe extern "system" fn(HANDLE, *mut Attributes) -> u8,
    preparsed: unsafe extern "system" fn(HANDLE, *mut Prep) -> u8,
    free: unsafe extern "system" fn(Prep) -> u8,
    product: Buf, maker: Option<Buf>, get_feature: Buf, get_input: Buf,
    caps: unsafe extern "system" fn(Prep, *mut Caps) -> i32,
    value_caps: unsafe extern "system" fn(i32, *mut ValueCaps, *mut u16, Prep) -> i32,
    usage_value: unsafe extern "system" fn(i32, u16, u16, u16, *mut u32, Prep, *mut u8, u32) -> i32,
}
const INPUT: i32 = 0;
const OUTPUT: i32 = 1;
const FEATURE: i32 = 2;
const HID_OK: i32 = 0x0011_0000; // HIDP_STATUS_SUCCESS
fn hid() -> Option<&'static Hid> {
    fn get<F: Copy>(n: PCSTR) -> Option<F> { proc("hid.dll", n) }
    static API: OnceLock<Option<Hid>> = OnceLock::new();
    API.get_or_init(|| {
        unsafe { LoadLibraryW(w!("hid.dll")) }.ok()?;
        Some(Hid {
            guid: get(s!("HidD_GetHidGuid"))?, attributes: get(s!("HidD_GetAttributes"))?, preparsed: get(s!("HidD_GetPreparsedData"))?, free: get(s!("HidD_FreePreparsedData"))?,
            product: get(s!("HidD_GetProductString"))?, maker: get(s!("HidD_GetManufacturerString")), get_feature: get(s!("HidD_GetFeature"))?, get_input: get(s!("HidD_GetInputReport"))?,
            caps: get(s!("HidP_GetCaps"))?, value_caps: get(s!("HidP_GetValueCaps"))?, usage_value: get(s!("HidP_GetUsageValue"))?,
        })
    }).as_ref()
}
/// Uma coleção HID aberta: atributos, nomes e relatórios.
struct Open { h: Handle, vendor: u16, product: u16, name: String, maker: String, prep: Prep, caps: Caps, full: bool }
impl Drop for Open { fn drop(&mut self) { if let (false, Some(a)) = (self.prep.is_null(), hid()) { unsafe { (a.free)(self.prep); } } } }
impl Open {
    /// `any`: sem permissão de leitura (teclado e mouse do sistema), abre só para os atributos.
    fn new(a: &Hid, path: &[u16], any: bool) -> Option<Self> {
        let open = |access: u32, flags| unsafe { CreateFileW(PCWSTR(path.as_ptr()), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, flags, None) }.ok().and_then(Handle::new);
        let (h, full) = match open(GENERIC_READ.0 | GENERIC_WRITE.0, FILE_FLAG_OVERLAPPED) { Some(h) => (h, true), None if any => (open(0, FILE_FLAGS_AND_ATTRIBUTES(0))?, false), None => return None };
        let mut o = Self { h, vendor: 0, product: 0, name: String::new(), maker: String::new(), prep: std::ptr::null_mut(), caps: Caps::default(), full };
        let mut at = Attributes { size: size_of::<Attributes>() as u32, ..Default::default() };
        unsafe {
            if (a.attributes)(o.h.raw(), &mut at) == 0 && !any { return None; }
            (o.vendor, o.product) = (at.vendor, at.product);
            if (a.preparsed)(o.h.raw(), &mut o.prep) == 0 { o.prep = std::ptr::null_mut(); }
            if o.prep.is_null() || (a.caps)(o.prep, &mut o.caps) != HID_OK { if !any { return None; } o.caps = Caps::default(); }
        }
        let text = |f: Buf| { let mut b = [0u16; 128]; unsafe { f(o.h.raw(), b.as_mut_ptr() as _, 254); } from_wide(&b) };
        (o.name, o.maker) = (text(a.product), if any { a.maker.map(text).unwrap_or_default() } else { String::new() });
        Some(o)
    }
    fn is_logitech(&self) -> bool { self.vendor == 0x046D && self.caps.page >= 0xFF00 && self.caps.output == 20 }
    fn is_ups(&self) -> bool { matches!(self.caps.page, 0x84 | 0x85) } // nobreak já aparece no Windows
    fn values(&self, a: &Hid, kind: i32) -> Vec<ValueCaps> {
        let mut n = match kind { INPUT => self.caps.input_values, OUTPUT => self.caps.output_values, _ => self.caps.feature_values };
        if self.prep.is_null() || !(1..=256).contains(&n) { return vec![]; }
        let mut v = vec![ValueCaps::default(); n as usize];
        if unsafe { (a.value_caps)(kind, v.as_mut_ptr(), &mut n, self.prep) } != HID_OK { return vec![]; }
        v.truncate(n as usize);
        v
    }
    /// Itens padrão de bateria num relatório de recurso ou de entrada.
    fn standard_level(&self, a: &Hid) -> Option<i32> {
        for (kind, len, get) in [(FEATURE, self.caps.feature, a.get_feature), (INPUT, self.caps.input, a.get_input)] {
            if len == 0 { continue; }
            for v in self.values(a, kind) {
                if !((v.page == 0x06 && v.usage == 0x20) || (v.page == 0x85 && matches!(v.usage, 0x64 | 0x65))) { continue; }
                let (mut b, mut val) = (vec![0u8; len as usize], 0u32);
                b[0] = v.report;
                unsafe {
                    if get(self.h.raw(), b.as_mut_ptr() as _, len as u32) == 0 { continue; }
                    if (a.usage_value)(kind, v.page, v.link, v.usage, &mut val, self.prep, b.as_mut_ptr(), len as u32) != HID_OK { continue; }
                }
                if let Some(p) = scaled(val as i32, v.min, v.max) { return Some(p); }
            }
        }
        None
    }

    // ---------- Logitech HID++ ----------
    /// Pede e espera a resposta que bata com (aparelho, recurso, função). None = sem resposta.
    fn ask(&self, dev: u8, feat: u8, func: u8, args: &[u8]) -> Option<[u8; 16]> {
        let mut out = [0u8; 20];
        out[..4].copy_from_slice(&[0x11, dev, feat, func << 4 | 0x0A]);
        out[4..4 + args.len()].copy_from_slice(args);
        if self.transfer(300, |h, o| unsafe { WriteFile(h, Some(&out), None, Some(o)) })? == 0 { return None; }
        let end = unsafe { GetTickCount64() } + 400;
        loop {
            let left = end.checked_sub(unsafe { GetTickCount64() }).filter(|l| *l > 0)?;
            let mut b = [0u8; 64];
            let n = self.transfer(left as u32, |h, o| unsafe { ReadFile(h, Some(&mut b), None, Some(o)) })?;
            if n < 7 || b[1] != dev { continue; }
            if b[0] == 0x11 && b[2] == feat && b[3] == out[3] { return b[4..20].try_into().ok(); }
            if matches!(b[2], 0xFF | 0x8F) && b[3] == feat { return None; } // erro: recurso ou aparelho indisponível
        }
    }
    /// Uma leitura ou escrita com prazo; só volta com ela terminada ou cancelada (o Windows usa a memória até lá).
    fn transfer(&self, ms: u32, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>) -> Option<u32> {
        unsafe {
            let ev = Handle::new(CreateEventW(None, true, false, None).ok()?)?;
            let mut o = OVERLAPPED { hEvent: ev.raw(), ..Default::default() };
            if let Err(e) = start(self.h.raw(), &mut o) { if e.code() != ERROR_IO_PENDING.to_hresult() { return None; } }
            let late = WaitForSingleObject(ev.raw(), ms) != WAIT_OBJECT_0;
            if late { let _ = CancelIo(self.h.raw()); }
            let mut n = 0;
            let ok = GetOverlappedResult(self.h.raw(), &o, &mut n, true).is_ok();
            (ok && !late).then_some(n)
        }
    }
    fn feature(&self, dev: u8, id: u16) -> Option<u8> { self.ask(dev, 0, 0, &id.to_be_bytes()).map(|r| r[0]).filter(|f| *f != 0) }
    fn level(&self, dev: u8) -> Option<i32> {
        let read = |id, func| self.feature(dev, id).and_then(|f| self.ask(dev, f, func, &[]));
        let volts = |r: [u8; 16]| { let mv = (r[0] as i32) << 8 | r[1] as i32; (2501..5000).contains(&mv).then(|| mv_to_pct(mv)) };
        read(0x1004, 1).filter(|r| r[0] <= 100).map(|r| r[0] as i32)
            .or_else(|| read(0x1000, 0).filter(|r| (1..=100).contains(&r[0])).map(|r| r[0] as i32))
            .or_else(|| read(0x1001, 0).and_then(volts)).or_else(|| read(0x1F20, 0).and_then(volts))
    }
    fn device_name(&self, dev: u8) -> String {
        let get = || {
            let f = self.feature(dev, 5)?;
            let len = self.ask(dev, f, 0, &[])?[0].min(64) as usize;
            let mut s = vec![];
            while s.len() < len { let Some(r) = self.ask(dev, f, 1, &[s.len() as u8]) else { break }; s.extend_from_slice(&r[..16.min(len - s.len())]); }
            Some(s.iter().map(|c| *c as char).collect::<String>().trim_end_matches(['\0', ' ']).to_owned())
        };
        get().unwrap_or_default()
    }
}
fn scaled(val: i32, min: i32, max: i32) -> Option<i32> {
    let (lo, hi) = if max <= min { (0, 100) } else { (min as i64, max as i64) };
    let v = val as i64;
    (lo..=hi).contains(&v).then(|| ((v - lo) * 100 / (hi - lo)) as i32)
}
/// Tensão de bateria de lítio (mV) em %, pela curva aproximada de descarga.
fn mv_to_pct(mv: i32) -> i32 {
    const T: [(i32, i32); 11] = [(4186, 100), (4067, 90), (3989, 80), (3922, 70), (3859, 60), (3811, 50), (3778, 40), (3751, 30), (3717, 20), (3671, 10), (3500, 0)];
    if mv >= T[0].0 { return 100; }
    T.windows(2).find(|w| mv >= w[1].0).map_or(0, |w| w[1].1 + (w[0].1 - w[1].1) * (mv - w[1].0) / (w[0].0 - w[1].0))
}

// ---------- procura ----------
struct Set(HDEVINFO);
impl Drop for Set { fn drop(&mut self) { unsafe { let _ = SetupDiDestroyDeviceInfoList(self.0); } } }
/// Caminhos das coleções HID presentes, terminados em zero.
fn hid_paths(a: &Hid) -> Vec<Vec<u16>> {
    let mut g = GUID::default();
    unsafe {
        (a.guid)(&mut g);
        let Ok(set) = SetupDiGetClassDevsW(Some(&g), None, None, DIGCF_DEVICEINTERFACE | DIGCF_PRESENT).map(Set) else { return vec![] };
        let mut id = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
        let mut v = vec![];
        for i in 0.. {
            if SetupDiEnumDeviceInterfaces(set.0, None, &g, i, &mut id).is_err() { break; }
            let mut need = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(set.0, &id, None, 0, Some(&mut need), None);
            if !(8..=4096).contains(&need) { continue; }
            let mut mem = vec![0u64; need as usize / 8 + 2]; // alinhado, com zeros no fim
            let d = mem.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*d).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set.0, &id, Some(d), need, None, None).is_err() { continue; }
            v.push(PCWSTR(&raw const (*d).DevicePath as _).as_wide().iter().copied().chain([0]).collect());
        }
        v
    }
}
fn add(v: &mut Vec<Device>, name: &str, pct: Option<i32>) { // um fone aparece em vários nós (mãos-livres, áudio...): fica um por nome
    let Some(pct) = pct.filter(|p| (0..=100).contains(p) && !name.is_empty()) else { return };
    match v.iter_mut().find(|d| eq_ignore_case(&d.name, name)) { Some(d) => d.pct = d.pct.max(pct), None => v.push(Device { name: name.into(), pct }) }
}
fn scan() -> Vec<Device> {
    let mut v = vec![];
    scan_bluetooth(&mut v);
    if let Some(a) = hid() { scan_hid(a, &mut v); }
    v.sort_by_key(|d| d.pct); // mais fraco primeiro
    v
}
const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5), pid: 2 };
const FRIENDLY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
const NAME: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac), pid: 10 };
fn scan_bluetooth(v: &mut Vec<Device>) {
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, None, None, DIGCF_ALLCLASSES | DIGCF_PRESENT).map(Set) else { return };
        let mut dd = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        for i in 0.. {
            if SetupDiEnumDeviceInfo(set.0, i, &mut dd).is_err() { break; }
            let (mut level, mut kind) = ([0u8; 1], DEVPROPTYPE::default());
            if SetupDiGetDevicePropertyW(set.0, &dd, &BATTERY, &mut kind, Some(&mut level), None, 0).is_err() || kind != DEVPROP_TYPE_BYTE { continue; }
            let text = |key: &DEVPROPKEY| {
                let (mut b, mut kind) = ([0u8; 512], DEVPROPTYPE::default());
                if SetupDiGetDevicePropertyW(set.0, &dd, key, &mut kind, Some(&mut b[..510]), None, 0).is_err() || kind != DEVPROP_TYPE_STRING { return String::new(); }
                from_wide(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
            };
            let mut name = text(&FRIENDLY);
            if name.is_empty() { name = text(&NAME); }
            add(v, &name, Some(level[0] as i32));
        }
    }
}
fn scan_hid(a: &Hid, v: &mut Vec<Device>) {
    let mut done: Vec<String> = vec![]; // um receptor Logitech tem várias coleções: consulta uma vez por aparelho
    for path in hid_paths(a) {
        let Some(o) = Open::new(a, &path, false) else { continue }; // teclado e mouse do sistema: o Windows não deixa abrir, e não precisa
        if o.is_logitech() {
            let low = lower(&from_wide(&path));
            let key = low.split("&col").next().unwrap_or_default().to_owned();
            if done.contains(&key) { continue; }
            done.push(key);
            let mut put = |dev: u8| { let level = o.level(dev); if level.is_some() { let n = o.device_name(dev); add(v, if n.is_empty() { &o.name } else { &n }, level); } level.is_some() };
            if !put(0xFF) { for dev in 1..=6 { put(dev); } } // ligado direto; senão, receptor Unifying/Lightspeed: até 6 aparelhos
        } else if !o.is_ups() { add(v, &o.name, o.standard_level(a)); }
    }
}

/// Seção da bateria no relatório da inspeção (BatDiagMarkdown): as coleções HID presentes, para ampliar os aparelhos
/// reconhecidos. Só leitura, sem número de série nem o caminho completo do aparelho.
pub fn diag_markdown() -> Res<String> {
    let mut md = String::from("| VID:PID | Interface | Nome | Fabricante | Página:uso | Relatórios (in/out/feat) | Abre | Bateria |\n|---|---|---|---|---|---|---|---|\n");
    for d in devices() { md += &format!("| - | lista atual do widget | {} | | | | | {}% |\n", d.name, d.pct); }
    let Some(a) = hid() else { return Ok(md + "\nhid.dll indisponível.\n") };
    let mut hpp = String::new();
    for path in hid_paths(a).into_iter().take(200) {
        let low = lower(&from_wide(&path));
        let part: String = ["&mi_", "&col"].iter().filter_map(|k| low.split_once(k).map(|(_, rest)| format!("{}{} ", &k[1..], rest.chars().take(2).collect::<String>()))).collect();
        let Some(o) = Open::new(a, &path, true) else { md += &format!("| ? | {part} | | | | | não | |\n"); continue };
        let mut pages = String::new();
        if !o.prep.is_null() {
            pages = format!("{:04X}:{:04X}", o.caps.page, o.caps.usage);
            for (kind, name) in [(INPUT, "in"), (OUTPUT, "out"), (FEATURE, "feat")] {
                for v in o.values(a, kind).iter().take(24).filter(|v| matches!(v.page, 0x06 | 0x84 | 0x85 | 0xFF00..)) { pages += &format!(" {name}#{:02X}={:04X}:{:02X}", v.report, v.page, v.usage); }
            }
        }
        let level = if o.full && !o.is_ups() { o.standard_level(a) } else { None };
        if o.full && o.is_logitech() {
            for dev in [0xFF, 1, 2, 3, 4, 5, 6] {
                let Some(r) = o.ask(dev, 0, 1, &[]) else { continue }; // getProtocolVersion
                hpp += &format!("- {:04X} aparelho {dev:02X}: HID++ {}.{}", o.product, r[0], r[1]);
                for f in [0x0005, 0x1000, 0x1001, 0x1004, 0x1F20] { hpp += &format!(", {f:04X}={}", o.feature(dev, f).map_or("não".into(), |x| format!("#{x}"))); }
                hpp += &format!(", nome \"{}\", bateria {}\n", o.device_name(dev), o.level(dev).map_or("sem leitura".into(), |l| format!("{l}%")));
            }
        }
        md += &format!("| {:04X}:{:04X} | {part} | {} | {} | {pages} | {}/{}/{} | {} | {} |\n", o.vendor, o.product, o.name, o.maker, o.caps.input, o.caps.output, o.caps.feature,
            if o.full { "leitura" } else { "só atributos" }, level.map_or(String::new(), |l| format!("{l}% (HID padrão)")));
    }
    Ok(md + "\nLogitech HID++ (só consultas de leitura):\n\n" + if hpp.is_empty() { "nenhuma resposta HID++\n" } else { &hpp })
}

/// Ícone pelo nome (o Windows não diz de forma confiável o tipo do aparelho).
pub fn icon(name: &str) -> &'static str {
    let l = lower(name);
    let has = |w: &[&str]| w.iter().any(|w| l.contains(w));
    if has(&["mouse", "mx ", "trackpad"]) { "M12 2a6 6 0 0 0-6 6v8a6 6 0 0 0 12 0V8a6 6 0 0 0-6-6zM12 6v4" }
    else if has(&["keyboard", "teclado", "keys"]) { "M2 6h20v12H2zM6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10" }
    else if has(&["controller", "gamepad", "xbox", "dualsense", "dualshock", "controle"]) { "M6 12h4M8 10v4M15 13h.01M18 11h.01M17.32 5H6.68a4 4 0 0 0-3.98 3.59L2 15a3 3 0 0 0 5.2 2.1L9 15h6l1.8 2.1A3 3 0 0 0 22 15l-.7-6.41A4 4 0 0 0 17.32 5z" }
    else { "M3 18v-6a9 9 0 0 1 18 0v6M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z" } // fone
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contas() {
        assert_eq!([5000, 4186, 4067, 4000, 3500, 3499].map(mv_to_pct), [100, 100, 90, 81, 0, 0]);
        assert_eq!((scaled(50, 0, 200), scaled(5, 1, 5), scaled(101, 0, 0), scaled(-1, 0, 10), scaled(i32::MAX, i32::MIN, i32::MAX)), (Some(25), Some(100), None, None, Some(100)));
        let mut v = vec![];
        for (n, p) in [("Fone", Some(40)), ("FONE", Some(60)), ("", Some(9)), ("Mouse", Some(101)), ("Mouse", None)] { add(&mut v, n, p); }
        assert_eq!(v, [Device { name: "Fone".into(), pct: 60 }]);
        assert_ne!(icon("MX Master 3"), icon("Teclado Sem Fio"));
    }
    #[test]
    fn procura_e_relatorio_nao_quebram() { // no wine quase não há aparelho: confere só que tudo responde
        assert!(scan().windows(2).all(|w| w[0].pct <= w[1].pct));
        assert!(diag_markdown().unwrap().contains("HID"));
    }
}
