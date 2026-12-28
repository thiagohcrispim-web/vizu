// reg.rs - registro. As funções sem caminho usam HKCU\Software\DesignThumbs, a chave de todos os ajustes do Vizu.
// Não renomeie valores: quem já usa o Vizu perderia o ajuste (docs/AJUSTES-E-CHAVES.md).
use crate::text::{from_wide, hs, wide_z};
use windows::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};
pub use windows::Win32::System::Registry::{HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

pub const KEY: &str = r"Software\DesignThumbs";

pub fn dword_at(root: HKEY, sub: &str, name: &str) -> Option<u32> {
    let (mut v, mut sz) = (0u32, 4u32);
    let r = unsafe { RegGetValueW(root, &hs(sub), &hs(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut sz)) };
    (r == ERROR_SUCCESS).then_some(v)
}
pub fn set_dword_at(root: HKEY, sub: &str, name: &str, v: u32) -> bool {
    unsafe { RegSetKeyValueW(root, &hs(sub), &hs(name), REG_DWORD.0, Some(&v as *const _ as _), 4) == ERROR_SUCCESS }
}
/// `max`: tamanho do buffer do C++ em unidades UTF-16, com o zero. Texto maior conta como ausente, igual lá.
pub fn str_at(root: HKEY, sub: &str, name: &str, max: usize) -> Option<String> {
    let mut b = vec![0u16; max];
    let mut sz = (max * 2) as u32;
    let r = unsafe { RegGetValueW(root, &hs(sub), &hs(name), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut sz)) };
    (r == ERROR_SUCCESS).then(|| from_wide(&b))
}
pub fn set_str_at(root: HKEY, sub: &str, name: &str, v: &str) -> bool {
    let w = wide_z(v);
    unsafe { RegSetKeyValueW(root, &hs(sub), &hs(name), REG_SZ.0, Some(w.as_ptr() as _), (w.len() * 2) as u32) == ERROR_SUCCESS }
}

pub fn read_dword(name: &str, def: u32) -> u32 { dword_at(HKEY_CURRENT_USER, KEY, name).unwrap_or(def) }
pub fn read_bool(name: &str, def: bool) -> bool { read_dword(name, def as u32) != 0 }
pub fn write_dword(name: &str, v: u32) -> bool { set_dword_at(HKEY_CURRENT_USER, KEY, name, v) }
pub fn write_bool(name: &str, v: bool) -> bool { write_dword(name, v as u32) }
/// Texto de até 1023 caracteres, como no ReadStr do C++.
pub fn read_str(name: &str, def: &str) -> String { str_at(HKEY_CURRENT_USER, KEY, name, 1024).unwrap_or_else(|| def.to_string()) }
pub fn write_str(name: &str, v: &str) -> bool { set_str_at(HKEY_CURRENT_USER, KEY, name, v) }
pub fn read_qword(name: &str, def: u64) -> u64 {
    let (mut v, mut sz) = (0u64, 8u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &hs(KEY), &hs(name), RRF_RT_REG_QWORD, None, Some(&mut v as *mut _ as _), Some(&mut sz)) };
    if r == ERROR_SUCCESS { v } else { def }
}
pub fn write_qword(name: &str, v: u64) -> bool {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &hs(KEY), &hs(name), REG_QWORD.0, Some(&v as *const _ as _), 8) == ERROR_SUCCESS }
}
pub fn delete(name: &str) { unsafe { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &hs(KEY), &hs(name)); } }

/// Edição instalada (vec::Edition no C++).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Edition { Lite = 0, Standard = 1, Ultra = 2 }
pub fn edition() -> Edition {
    match dword_at(HKEY_CURRENT_USER, KEY, "Edition") {
        Some(0) => Edition::Lite,
        Some(2) => Edition::Ultra,
        Some(_) => Edition::Standard,
        // Sem a chave (veio de versões antigas): quem já tinha o conversor da 9.7 fica no Ultra; os demais no Vizu.
        None if read_dword("VectorConverterInstalled", 0) != 0 => Edition::Ultra,
        None => Edition::Standard,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::IsolatedRegistry;
    #[test]
    fn ida_e_volta() {
        let _r = IsolatedRegistry::new();
        assert_eq!(read_dword("X", 7), 7);
        write_dword("X", 0xFFFF_FFFF);
        assert_eq!(read_dword("X", 7), u32::MAX);
        write_str("S", "maçã 🍎");
        assert_eq!(read_str("S", ""), "maçã 🍎");
        assert_eq!(str_at(HKEY_CURRENT_USER, KEY, "S", 4), None); // não cabe no buffer: ausente
        assert_eq!(read_dword("S", 3), 3); // tipo errado: padrão
        write_qword("Q", 1 << 40);
        assert_eq!(read_qword("Q", 0), 1 << 40);
        delete("X");
        assert_eq!(read_dword("X", 7), 7);
    }
    #[test]
    fn edicoes() {
        let _r = IsolatedRegistry::new();
        assert_eq!(edition(), Edition::Standard);
        write_dword("VectorConverterInstalled", 1);
        assert_eq!(edition(), Edition::Ultra);
        for (v, e) in [(0, Edition::Lite), (1, Edition::Standard), (2, Edition::Ultra), (9, Edition::Standard)] {
            write_dword("Edition", v);
            assert_eq!(edition(), e);
        }
    }
}
