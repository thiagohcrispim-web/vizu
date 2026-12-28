// error.rs - erro único da biblioteca. Função que ainda não foi portada devolve NotPorted: nunca finge que funcionou.
use std::{collections::HashSet, fmt, sync::Mutex};

pub type Res<T> = Result<T, Error>;

#[derive(Debug, Clone)]
pub enum Error {
    NotPorted(&'static str),
    Win(windows::core::Error),
    /// Texto pronto para a tela (já no idioma da pessoa).
    Msg(String),
}

impl Error {
    pub fn msg(s: impl Into<String>) -> Self { Self::Msg(s.into()) }
    /// Para devolver por COM (DLL de miniaturas).
    pub fn hresult(&self) -> windows::core::HRESULT {
        match self {
            Self::NotPorted(_) => windows::Win32::Foundation::E_NOTIMPL,
            Self::Win(e) => e.code(),
            Self::Msg(_) => windows::Win32::Foundation::E_FAIL,
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotPorted(n) => write!(f, "ainda não portado para Rust: {n}"),
            Self::Win(e) => write!(f, "{} (0x{:08X})", e.message(), e.code().0 as u32),
            Self::Msg(s) => f.write_str(s),
        }
    }
}
impl std::error::Error for Error {}
impl From<windows::core::Error> for Error { fn from(e: windows::core::Error) -> Self { Self::Win(e) } }
impl From<std::io::Error> for Error { fn from(e: std::io::Error) -> Self { Self::Msg(e.to_string()) } }

/// Registra no erros.log (uma vez por função e por execução; nunca envia relatório) e devolve o erro.
/// Use pela macro: `return Err(not_ported!("formats::render"))`.
pub fn not_ported(name: &'static str) -> Error {
    static SEEN: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let fresh = SEEN.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashSet::new).insert(name);
    if fresh { crate::diag::log(&format!("NÃO PORTADO: {name}")); }
    Error::NotPorted(name)
}
#[macro_export]
macro_rules! not_ported { ($name:literal) => { $crate::error::not_ported($name) }; }
