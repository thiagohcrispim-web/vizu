//! Fonte: Vizu.cpp 5353-5461 (Novo > Pasta Padrão Maker). Dono: D.
use std::{collections::HashSet, fs::{self, OpenOptions}, io::{Read, Write}, path::{Path, PathBuf}};
use vizu_core::{error::{Error, Res}, i18n::t, text::{data_path, dir_of, hp, hs, is_file, lower}};
use windows::Win32::{Foundation::*, System::{Com::CoTaskMemFree, Registry::*}, UI::Shell::{Common::ITEMIDLIST, *}};

const DEFAULT: [&str; 3] = ["Edit", "Links", "Preview"];
/// Lista de pastas em %LOCALAPPDATA%\DesignThumbs\pastas.txt (uma por linha; "Links\Fontes" cria subpasta).
fn folder_list() -> Vec<String> {
    let mut b = vec![];
    if let Some(f) = data_path("pastas.txt") {
        if let Ok(mut h) = OpenOptions::new().write(true).create_new(true).open(&f) { let _ = h.write_all(b"\xEF\xBB\xBFEdit\r\nLinks\r\nPreview\r\n"); } // com BOM o Bloco de Notas abre certo
        if let Ok(h) = fs::File::open(&f) { let _ = h.take(16383).read_to_end(&mut b); }
    }
    parse(&b)
}
fn parse(b: &[u8]) -> Vec<String> {
    let txt = String::from_utf8_lossy(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)).into_owned();
    let out: Vec<_> = txt.split(['\n', '\r']).map(|l| l.trim_matches([' ', '\t', '\\', '/'])).filter(|l| !l.is_empty() && !l.contains([':', '*', '?', '"', '<', '>', '|']) && !l.contains("..")).map(String::from).collect();
    if out.is_empty() { DEFAULT.map(String::from).into() } else { out }
}

// O Explorer ordena o menu Novo pela extensão: começar com "0" deixa o item logo depois de Pasta e Atalho.
const EXT: &str = r"Software\Classes\.0pastapadraomaker";
const EXT_OLD: &str = r"Software\Classes\.designpeekfolders"; // v6
const PROG_ID: &str = "DesignThumbs.PastaPadraoMaker";
/// Botão direito no fundo de uma pasta e na área de trabalho: abre a Limpeza.
const CLEAN: [&str; 2] = [r"Software\Classes\Directory\Background\shell\DesignThumbs.LimparTemp", r"Software\Classes\DesktopBackground\shell\DesignThumbs.LimparTemp"];

fn put(key: &str, name: Option<&str>, kind: REG_VALUE_TYPE, v: &str) -> Res<()> {
    let (v, name) = (hs(v), name.map(hs));
    let name = name.as_ref().map_or(windows::core::PCWSTR::null(), |n| windows::core::PCWSTR(n.as_ptr()));
    Ok(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &hs(key), name, kind.0, Some(v.as_ptr() as _), (v.len() as u32 + 1) * 2) }.ok()?)
}
fn drop_tree(key: &str) { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &hs(key)); } }

/// Liga ou tira a entrada do menu Novo do Explorer. O Explorer chama "Vizu.exe /newfolders <arquivo novo>".
pub fn set(on: bool) -> Res<()> {
    let prog = format!(r"Software\Classes\{PROG_ID}");
    for k in [EXT, EXT_OLD, &prog, CLEAN[0], CLEAN[1]] { drop_tree(k); }
    let add = || -> Res<()> {
        let exe = std::env::current_exe()?;
        let exe = exe.to_string_lossy();
        put(EXT, None, REG_SZ, PROG_ID)?;
        put(&format!(r"{EXT}\ShellNew"), Some("Command"), REG_SZ, &format!("\"{exe}\" /newfolders \"%1\""))?;
        put(&prog, None, REG_SZ, t("Pastas Padrão Vizu", "Vizu folder set", "Carpetas estándar Vizu"))?;
        put(&format!(r"{prog}\DefaultIcon"), None, REG_SZ, r"%SystemRoot%\System32\imageres.dll,3")?;
        for k in CLEAN {
            put(k, Some("MUIVerb"), REG_SZ, t("Limpeza do Vizu", "Vizu Cleanup", "Limpieza de Vizu"))?;
            put(k, Some("Icon"), REG_EXPAND_SZ, r"%SystemRoot%\System32\imageres.dll,-54")?;
            put(&format!(r"{k}\command"), None, REG_SZ, &format!("\"{exe}\" /cleantemp"))?;
        }
        Ok(())
    };
    let r = if on { add() } else { Ok(()) };
    drop_tree(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Discardable\PostSetup\ShellNew"); // o Explorer guarda a lista do menu Novo em cache
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None); }
    r
}

struct Pidl(*mut ITEMIDLIST);
impl Pidl { fn of(p: &Path) -> Option<Self> { let mut o = std::ptr::null_mut(); unsafe { SHParseDisplayName(&hp(p), None, &mut o, 0, None) }.ok().filter(|_| !o.is_null()).map(|_| Self(o)) } }
impl Drop for Pidl { fn drop(&mut self) { unsafe { CoTaskMemFree(Some(self.0 as _)); } } }

/// Cria as pastas da lista em `dir`; devolve as de primeiro nível.
fn make(dir: &Path, names: &[String]) -> Vec<PathBuf> {
    let (mut tops, mut seen) = (vec![], HashSet::new());
    for name in names {
        let f = dir.join(name.replace('/', "\\"));
        let r = unsafe { SHCreateDirectoryExW(None, &hp(&f), None) } as u32; // cria subpastas também
        if ![ERROR_SUCCESS.0, ERROR_ALREADY_EXISTS.0, ERROR_FILE_EXISTS.0].contains(&r) { continue; }
        if !lower(name).ends_with("_morto") { let _ = fs::create_dir(f.join("_Morto")); } // v9.2: pasta "_Morto" em cada uma
        let top = dir.join(name.split(['\\', '/']).next().unwrap_or_default());
        if !seen.insert(lower(&top.to_string_lossy())) { continue; }
        unsafe { SHChangeNotify(SHCNE_MKDIR, SHCNF_PATHW, Some(hp(&top).as_ptr() as _), None); }
        tops.push(top);
    }
    tops
}
/// "/newfolders": cria as pastas de pastas.txt no lugar do arquivo que o Explorer criou, e deixa todas selecionadas.
pub fn create_folders(new_item: &Path) -> Res<()> {
    let dir = dir_of(new_item);
    if is_file(new_item) { let _ = fs::remove_file(new_item); }
    let tops = make(&dir, &folder_list());
    if tops.is_empty() { return Err(Error::msg(t("Não foi possível criar as pastas aqui.", "Couldn't create the folders here.", "No se pudieron crear las carpetas aquí."))); }
    let items: Vec<_> = tops.iter().filter_map(|p| Pidl::of(p)).collect();
    if let (Some(folder), false) = (Pidl::of(&dir), items.is_empty()) {
        let children: Vec<*const ITEMIDLIST> = items.iter().map(|p| unsafe { ILFindLastID(p.0) } as *const _).collect();
        unsafe { let _ = SHOpenFolderAndSelectItems(folder.0, Some(&children), 0); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::GUID;
    use vizu_core::{reg::str_at, testutil::IsolatedRegistry};
    #[test]
    fn lista_e_pastas() {
        assert_eq!(parse(b"\xEF\xBB\xBF Edit \r\nLinks/Fontes\\\r\n\r\n..\\fora\r\nC:\\x\r\nMa\xC3\xA7\xC3\xA3"), ["Edit", "Links/Fontes", "Maçã"]);
        assert_eq!(parse(b"\r\n"), DEFAULT);
        let d = std::env::temp_dir().join(format!("vizu-pastas-{:?}", GUID::new().unwrap()));
        fs::create_dir(&d).unwrap();
        let tops = make(&d, &["Edit".into(), "Links/Fontes".into(), "links".into(), "_Morto".into()]);
        assert_eq!(tops, [d.join("Edit"), d.join("Links"), d.join("_Morto")]);
        assert!(d.join(r"Links\Fontes\_Morto").is_dir() && d.join(r"Links\_Morto").is_dir() && !d.join(r"_Morto\_Morto").exists());
        fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn registro() {
        let _r = IsolatedRegistry::new();
        let read = |k: &str, n: &str| str_at(HKEY_CURRENT_USER, k, n, 1024);
        put(EXT_OLD, None, REG_SZ, "velho").unwrap();
        set(true).unwrap();
        assert!(read(EXT_OLD, "").is_none());
        assert_eq!(read(EXT, "").as_deref(), Some(PROG_ID));
        assert!(read(&format!(r"{EXT}\ShellNew"), "Command").unwrap().ends_with("\" /newfolders \"%1\""));
        assert!(CLEAN.iter().all(|k| read(&format!(r"{k}\command"), "").unwrap().ends_with("\" /cleantemp")));
        set(false).unwrap();
        assert!([EXT, CLEAN[0], CLEAN[1]].iter().all(|k| read(k, "").is_none()) && read(CLEAN[0], "MUIVerb").is_none());
    }
}
