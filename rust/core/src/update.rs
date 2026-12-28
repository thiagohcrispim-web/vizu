//! Procura e baixa versão nova. Fonte: Update.h. Dono: D (compare já portado).
use crate::{error::{Error, Res}, http, text::{hp, hs, temp_dir}, vector_bundle};
use std::{cell::{Cell, RefCell}, cmp::Ordering, fs, path::PathBuf};
use windows::{core::{implement, Result, HRESULT, PCWSTR}, Win32::{Foundation::E_NOTIMPL, System::Com::{Urlmon::*, *}}};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Release { pub tag: String, pub url: String, pub sha256: String }

/// "v8.1.2" contra "8.2": número que falta vale 0.
pub fn compare(a: &str, b: &str) -> Ordering {
    let nums = |s: &str| {
        let (mut n, mut rest) = ([0u32; 3], s.strip_prefix(['v', 'V']).unwrap_or(s));
        for slot in &mut n {
            let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            let Ok(v) = rest[..end].parse() else { break };
            *slot = v;
            let Some(r) = rest[end..].strip_prefix('.') else { break };
            rest = r;
        }
        n
    };
    nums(a).cmp(&nums(b))
}
/// Texto de uma chave do JSON (JsonString): o arquivo é nosso e simples, sem escapes.
fn field(j: &str, key: &str) -> String {
    let find = || { let rest = &j[j.find(&format!("\"{key}\""))? + key.len() + 2..]; let rest = &rest[rest.find(':')?..]; let rest = &rest[rest.find('"')? + 1..]; Some(rest[..rest.find('"')?].to_string()) };
    find().unwrap_or_default()
}
fn parse(json: &str) -> Res<Release> {
    let r = Release { tag: field(json, "version"), url: field(json, "url"), sha256: field(json, "sha256") };
    if r.tag.is_empty() || r.url.is_empty() || r.sha256.len() != 64 { return Err(Error::msg("latest.json incompleto")); }
    Ok(r)
}
/// Última versão publicada (latest.json). Sem SHA-256 não há atualização. Bloqueia: chame de outra thread.
pub fn latest() -> Res<Release> {
    let b = http::get("raw.githubusercontent.com", "/thiagohcrispim-web/vizu/main/latest.json").ok_or_else(|| Error::msg("sem resposta do servidor de atualização"))?;
    parse(&String::from_utf8_lossy(&b))
}

/// Andamento do URLDownloadToFile, de 0 a 100. Só OnProgress interessa; o resto da interface é obrigatório.
#[implement(IBindStatusCallback)]
struct Percent { now: std::rc::Rc<Cell<Option<u32>>>, tell: std::rc::Rc<RefCell<Box<dyn FnMut(u32)>>> }
impl IBindStatusCallback_Impl for Percent_Impl {
    fn OnStartBinding(&self, _: u32, _: windows::core::Ref<IBinding>) -> Result<()> { Ok(()) }
    fn GetPriority(&self) -> Result<i32> { Err(E_NOTIMPL.into()) }
    fn OnLowResource(&self, _: u32) -> Result<()> { Ok(()) }
    fn OnProgress(&self, got: u32, total: u32, _: u32, _: &PCWSTR) -> Result<()> {
        let pct = if total > 0 { (100 * got as u64 / total as u64) as u32 } else { return Ok(()) };
        if pct <= 100 && self.now.replace(Some(pct)) != Some(pct) { let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.tell.borrow_mut())(pct))); }
        Ok(())
    }
    fn OnStopBinding(&self, _: HRESULT, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn GetBindInfo(&self, _: *mut u32, _: *mut BINDINFO) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn OnDataAvailable(&self, _: u32, _: u32, _: *const FORMATETC, _: *const STGMEDIUM) -> Result<()> { Ok(()) }
    fn OnObjectAvailable(&self, _: *const windows::core::GUID, _: windows::core::Ref<windows::core::IUnknown>) -> Result<()> { Ok(()) }
}

/// Nome da release ("Vizu_Setup_9.8.11_x64.exe"), só com caracteres seguros.
fn file_name(url: &str) -> String {
    let n: String = url.rsplit('/').next().unwrap_or_default().encode_utf16().map(|c| char::from_u32(c as u32).filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).unwrap_or('_')).collect();
    if n.is_empty() || n.len() > 100 { "Vizu_Setup.exe".into() } else { n }
}
/// Baixa para a pasta temporária e confere o SHA-256. `tell`: 0 a 100.
pub fn download(r: &Release, tell: &mut dyn FnMut(u32)) -> Res<PathBuf> {
    let path = temp_dir().join(file_name(&r.url));
    let _ = fs::remove_file(&path);
    // O callback COM exige 'static, mas só é usado até URLDownloadToFileW voltar.
    let tell: Box<dyn FnMut(u32) + '_> = Box::new(tell);
    let tell: Box<dyn FnMut(u32)> = unsafe { std::mem::transmute(tell) };
    let tell = std::rc::Rc::new(RefCell::new(tell));
    let bar: IBindStatusCallback = Percent { now: Default::default(), tell: tell.clone() }.into();
    let got = unsafe { URLDownloadToFileW(None, &hs(&r.url), &hp(&path), 0, &bar) };
    drop(tell.replace(Box::new(|_| ()))); // se o Windows ainda guardar o callback, ele já não aponta para quem chamou
    got?;
    if !vector_bundle::matches(&path, &r.sha256) { // download corrompido ou adulterado
        let _ = fs::remove_file(&path);
        return Err(Error::msg("o arquivo baixado não confere com o SHA-256"));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versoes() {
        for (a, b, o) in [("v20.3.1", "20.3.1", Ordering::Equal), ("9.14.5", "20.0", Ordering::Less), ("20.10", "20.9.9", Ordering::Greater), ("", "0.0.1", Ordering::Less), ("1.x", "1.0", Ordering::Equal)] { assert_eq!(compare(a, b), o, "{a} {b}"); }
    }
    #[test]
    fn le_o_latest_json() {
        let ok = format!(r#"{{ "version": "20.4.0", "url": "https://x/Vizu_Setup_20.4.0_x64.exe",  "sha256": "{}" }}"#, "a".repeat(64));
        let r = parse(&ok).unwrap();
        assert_eq!((r.tag.as_str(), file_name(&r.url).as_str()), ("20.4.0", "Vizu_Setup_20.4.0_x64.exe"));
        assert!(parse(&ok.replace("aaaa\"", "\"")).is_err() && parse(&ok.replace("version", "v")).is_err() && parse("").is_err() && parse("{\"version\"").is_err());
        let repo = parse(include_str!("../../../latest.json")).unwrap();
        assert!(compare(&repo.tag, "20.0").is_ge());
        assert_eq!(file_name("https://x/a b&ç.exe"), "a_b__.exe");
        assert_eq!([file_name("https://x/"), file_name(&"y".repeat(101))], ["Vizu_Setup.exe", "Vizu_Setup.exe"]);
    }
    #[test]
    fn baixa_e_confere() { // arquivo local: nada sai para a rede
        let _com = crate::win::Com::sta();
        let src = std::env::temp_dir().join(format!("vizu-origem-{}.bin", std::process::id()));
        fs::write(&src, vec![5u8; 300_000]).unwrap();
        let mut r = Release { tag: "1".into(), url: String::new(), sha256: vector_bundle::file_sha256(&src).unwrap().to_uppercase() };
        // o destino é a mesma pasta temporária: muda o nome para não baixar em cima da origem
        let dir = std::env::temp_dir().join(format!("vizu-pub-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::copy(&src, dir.join("Vizu_Setup_teste.exe")).unwrap();
        r.url = format!("file:///{}/Vizu_Setup_teste.exe", dir.to_string_lossy().replace('\\', "/"));
        let p = download(&r, &mut |v| assert!(v <= 100)).unwrap();
        assert_eq!((p.file_name().unwrap().to_str(), fs::read(&p).unwrap().len()), (Some("Vizu_Setup_teste.exe"), 300_000));
        r.sha256.replace_range(..1, if r.sha256.starts_with('0') { "1" } else { "0" });
        assert!(download(&r, &mut |_| ()).is_err() && !p.exists()); // adulterado: não fica no disco
        let _ = (fs::remove_file(&src), fs::remove_dir_all(&dir));
    }
}
