// app.rs - o pouco que o programa inteiro divide: instância, janela principal, tema e a lista de arquivos em uso.
// O resto do estado é de cada módulo (thread_local! privado), alcançado só pelas funções públicas dele.
use crate::toast;
use std::{cell::{Cell, RefCell}, rc::Rc, sync::atomic::{AtomicIsize, Ordering::Relaxed}};
use vizu_core::{error::{Error, Res}, ui::{make_theme, Theme, ThemeMode}, win::Target};
use windows::Win32::{Foundation::{HINSTANCE, HWND}, System::LibraryLoader::GetModuleHandleW};

static MAIN: AtomicIsize = AtomicIsize::new(0);
thread_local! { // só na thread das janelas
    static THEME: RefCell<Rc<Theme>> = RefCell::new(Rc::new(make_theme(ThemeMode::Dark, false)));
    static LIST: Cell<Option<HWND>> = const { Cell::new(None) };
}

pub fn inst() -> HINSTANCE { unsafe { GetModuleHandleW(None) }.unwrap_or_default().into() }
/// Janela principal (VizuWnd), de qualquer thread. Antes de ela existir é nula, e as mensagens não vão a lugar nenhum.
pub fn main_target() -> Target { Target::new(HWND(MAIN.load(Relaxed) as _)) }
pub fn main_wnd() -> HWND { main_target().hwnd() }
pub fn set_main_wnd(h: HWND) { MAIN.store(h.0 as isize, Relaxed); }

/// O tema atual. Guarde o Rc durante o desenho: ele não muda no meio.
pub fn theme() -> Rc<Theme> { THEME.with_borrow(Rc::clone) }
pub fn set_theme(t: Theme) { THEME.set(Rc::new(t)); }

/// Lista de arquivos do Explorer (SHELLDLL_DefView) de onde veio o último Espaço ou Alt (g_defView).
pub fn file_list() -> Option<HWND> { LIST.get() }
pub fn set_file_list(h: Option<HWND>) { LIST.set(h); }

/// Resultado de algo que a pessoa pediu: o erro aparece num aviso, inclusive "ainda não portado".
pub fn show(r: Res<()>) {
    let Err(e) = r else { return };
    let title = if matches!(e, Error::NotPorted(_)) { "Ainda não portado para Rust" } else { vizu_core::i18n::t("Não foi possível concluir", "Couldn't finish", "No se pudo completar") };
    vizu_core::diag::log(&format!("falhou: {e}"));
    toast::set_action(toast::Action::Nothing);
    toast::show(title, &e.to_string(), 6000, toast::State::Error);
}
