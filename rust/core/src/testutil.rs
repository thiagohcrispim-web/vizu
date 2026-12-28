// testutil.rs - HKCU desviado para uma chave temporária durante o teste (tests/isolated_registry.h).
// Nenhum teste toca nos ajustes de um Vizu de verdade, e relatórios de erro e atualização ficam desligados.
use crate::text::hs;
use std::sync::{Mutex, MutexGuard};
use windows::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};

static ONE: Mutex<()> = Mutex::new(()); // o desvio vale para o processo inteiro: um teste por vez
pub struct IsolatedRegistry { key: HKEY, path: String, _one: MutexGuard<'static, ()> }

impl IsolatedRegistry {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let one = ONE.lock().unwrap_or_else(|p| p.into_inner());
        let path = format!(r"Software\Vizu-test-{:?}", windows::core::GUID::new().expect("GUID"));
        let mut key = HKEY::default();
        unsafe {
            assert_eq!(RegCreateKeyExW(HKEY_CURRENT_USER, &hs(&path), None, None, REG_OPTION_NON_VOLATILE, KEY_ALL_ACCESS, None, &mut key, None), ERROR_SUCCESS);
            assert_eq!(RegOverridePredefKey(HKEY_CURRENT_USER, Some(key)), ERROR_SUCCESS);
        }
        crate::reg::write_dword("SendReports", 0);
        crate::reg::write_dword("AutoUpdate", 0);
        Self { key, path, _one: one }
    }
}
impl Drop for IsolatedRegistry {
    fn drop(&mut self) {
        unsafe {
            let _ = RegOverridePredefKey(HKEY_CURRENT_USER, None);
            let _ = RegCloseKey(self.key);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &hs(&self.path));
        }
    }
}
