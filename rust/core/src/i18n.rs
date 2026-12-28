// i18n.rs - textos em português, inglês e espanhol. Idioma do Windows por padrão; pode ser trocado nas Configurações.
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
pub enum Lang { Pt = 0, En = 1, Es = 2 }
static OVERRIDE: AtomicI32 = AtomicI32::new(-1); // -1 = automático

fn from_id(v: i32) -> Lang { match v { 0 => Lang::Pt, 2 => Lang::Es, _ => Lang::En } }
fn from_langid(id: u16) -> Lang { match id & 0x3FF { 0x16 => Lang::Pt, 0x0A => Lang::Es, _ => Lang::En } }

pub fn current() -> Lang {
    match OVERRIDE.load(Relaxed) { v if v >= 0 => from_id(v), _ => from_langid(unsafe { GetUserDefaultUILanguage() }) }
}
/// None = automático (idioma do Windows).
pub fn set_override(l: Option<Lang>) { OVERRIDE.store(l.map_or(-1, |l| l as i32), Relaxed); }
/// Lê a escolha salva nas configurações (0 = automático, 1 PT, 2 EN, 3 ES).
pub fn load() {
    let v = crate::reg::read_dword("Language", 0);
    set_override((1..=3).contains(&v).then(|| from_id(v as i32 - 1)));
}
/// T(pt, en, es) do C++. Para textos com valores, use a macro `tf!`.
pub fn t<'a>(pt: &'a str, en: &'a str, es: &'a str) -> &'a str { match current() { Lang::Pt => pt, Lang::En => en, Lang::Es => es } }

/// Mês por extenso, 1 a 12 (agenda, calendário e tutorial).
pub fn month_name(m: u32) -> &'static str {
    let l = match current() {
        Lang::Pt => ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
        Lang::En => ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
        Lang::Es => ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
    };
    l[(m as usize + 11) % 12]
}

/// `tf!(("{} de {}", "{} of {}", "{} de {}"), a, b)`: format! no idioma da pessoa.
#[macro_export]
macro_rules! tf {
    (($pt:literal, $en:literal, $es:literal) $(, $a:expr)* $(,)?) => {
        match $crate::i18n::current() {
            $crate::i18n::Lang::Pt => format!($pt $(, $a)*),
            $crate::i18n::Lang::En => format!($en $(, $a)*),
            $crate::i18n::Lang::Es => format!($es $(, $a)*),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idiomas() {
        assert_eq!([0x0416, 0x0816, 0x0409, 0x040A, 0x080A, 0x0407].map(from_langid), [Lang::Pt, Lang::Pt, Lang::En, Lang::Es, Lang::Es, Lang::En]);
        let _r = crate::testutil::IsolatedRegistry::new(); // também segura os outros testes que leem o idioma
        for (v, s) in [(1, "a"), (2, "b"), (3, "c")] {
            crate::reg::write_dword("Language", v);
            load();
            assert_eq!(t("a", "b", "c"), s);
        }
        assert_eq!(tf!(("{} de {}", "{} of {}", "{} de {}!"), 1, 2), "1 de 2!");
        crate::reg::write_dword("Language", 9);
        load();
        assert_eq!(OVERRIDE.load(Relaxed), -1);
    }
}
