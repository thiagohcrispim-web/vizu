//! Fonte: Vizu.cpp 5463-5586 (/diag). Dono: D. Textos só em português, como no C++: quem lê é o suporte.
use crate::{autostart, hotkeys, win};
use std::{fmt::Display, path::Path, time::Instant};
use vizu_core::{convert, error::Res, formats, pdf, reg::{self, str_at, Edition}, text::{eq_ignore_case, ext_of, from_wide, hs}, win::{open_stream, Handle}, VERSION};
use windows::{core::{w, PWSTR}, Win32::{Foundation::HANDLE, Security::*, System::{Registry::HKEY_CLASSES_ROOT, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}}};

const PREVIEW: &str = "{8895b1c6-b41f-4c1c-a562-0d564250836f}";
const THUMBNAIL: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
pub const VIZU: &str = "{9E85547E-13C6-4C5E-95CC-990C74D9BB3F}";

fn result<T, E: Display>(r: &Result<T, E>) -> String { match r { Ok(_) => "OK".into(), Err(e) => format!("FALHOU ({e})") } }
fn yes(b: bool) -> &'static str { if b { "sim" } else { "NÃO" } }
fn or_none(s: Option<String>) -> String { s.filter(|s| !s.is_empty()).unwrap_or_else(|| "(nenhum)".into()) }
fn show(text: &str, title: &str) { unsafe { MessageBoxW(None, &hs(text), &hs(title), MB_OK | MB_ICONINFORMATION); } }

/// Qual gerador de miniaturas o Windows usa de fato (outro programa pode ter tomado o lugar).
pub fn thumbnailer(ext: &str) -> Option<String> {
    let (mut b, mut n) = ([0u16; 128], 128);
    unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_SHELLEXTENSION, &hs(ext), &hs(THUMBNAIL), Some(PWSTR(b.as_mut_ptr())), &mut n) }.ok().ok()?;
    Some(from_wide(&b)).filter(|s| !s.is_empty())
}
/// Passo a passo de como o arquivo é lido.
fn file_report(path: &Path) -> String {
    let (ext, class) = (ext_of(path), |k: &str| str_at(HKEY_CLASSES_ROOT, k, "", 256));
    let mut r = vec![format!("Vizu {VERSION}  ·  {}", path.display()), format!("Extensão: {ext}  ·  tratada pelo Vizu: {}", yes(formats::handles(&ext)))];
    let s = open_stream(path);
    r.push(format!("Abrir arquivo: {}", result(&s)));
    if let Ok(s) = s {
        let mut magic = [0u8; 4];
        unsafe { let _ = s.Read(magic.as_mut_ptr() as _, 4, None); }
        r.push(format!("Começo do arquivo: {}", magic.iter().take_while(|&&c| c != 0).map(|&c| c as char).collect::<String>()));
        let t = Instant::now();
        let doc = pdf::render(&s, 512, 0);
        r.push(format!("Leitor de PDF do Windows, página 1: {}  ·  páginas: {} ({} ms)", result(&doc), doc.as_ref().map_or(0, |d| d.1), t.elapsed().as_millis()));
        let t = Instant::now();
        let img = formats::render(&s, &ext, 512, 1, true);
        let (w, h, pages) = img.as_ref().map_or((0, 0, 0), |i| (i.dib.w, i.dib.ht, i.pages));
        r.push(format!("Render (página 2): {}  ·  {w}x{h}  ·  páginas: {pages}  ({} ms)", result(&img), t.elapsed().as_millis()));
        if let Ok(i) = &img { // imagem toda branca = o arquivo não trouxe imagem utilizável
            let white = i.dib.pixels().chunks_exact(4).filter(|p| p[..3].iter().all(|&c| c > 250)).count();
            r.push(format!("Pixels brancos: {}%", white * 100 / (w * h).max(1) as usize));
        }
        match formats::get_info(&s, &ext) { Ok(i) => r.push(format!("Informações: páginas {}  ·  {}", i.pages, i.page_size)), Err(e) => r.push(format!("Informações: {e}")) }
        if let Ok(p) = formats::read_psd_header(&s) {
            r.push(format!("PSD: {}  ·  {}x{}  ·  {} bits  ·  modo {}  ·  canais {}  ·  imagem pronta real: {}", if p.psb { "PSB" } else { "PSD" }, p.w, p.h, p.depth, p.mode, p.channels,
                match formats::psd_has_real_composite(&s) { Ok(true) => "sim".into(), Ok(false) => "NÃO (Maximizar compatibilidade desligado)".into(), Err(e) => e.to_string() }));
            r.push(format!("Montagem pelas camadas: {}", result(&formats::psd_layers(&s, 256))));
        }
    }
    let t = Instant::now();
    let img = convert::render_file(path, 512, 0);
    r.push(format!("RenderFile (usado pelo preview): {}  ·  páginas: {}  ({} ms)", result(&img), img.as_ref().map_or(0, |i| i.pages), t.elapsed().as_millis()));
    let panel = |k: &str| or_none(class(&format!(r"{k}\ShellEx\{PREVIEW}")));
    r.push(format!("Painel Alt+P registrado para {ext}: {}", panel(&ext)));
    let prog = class(&ext).filter(|p| !p.is_empty());
    r.push(format!("Programa padrão: {}  ·  painel dele: {}", or_none(prog.clone()), prog.map_or("(nenhum)".into(), |p| panel(&p))));
    let thumb = thumbnailer(&ext);
    let ours = thumb.as_deref().is_some_and(|c| eq_ignore_case(c, VIZU));
    let who = or_none(thumb.map(|c| match class(&format!(r"CLSID\{c}")).filter(|n| !n.is_empty()) { Some(n) => format!("{c} ({n})"), None => c }));
    r.push(format!("Miniatura usada pelo Windows para {ext}: {who}  ·  é do Vizu: {}", yes(ours)));
    r.extend(["".into(), "Ctrl+C copia este texto.\r\n".into()]);
    r.join("\r\n")
}
pub fn file(p: &Path) -> Res<()> { show(&file_report(p), "Vizu — diagnóstico"); Ok(()) }

pub fn elevated() -> bool {
    let (mut tok, mut el, mut n) = (HANDLE::default(), TOKEN_ELEVATION::default(), 0);
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() { return false; }
        let Some(tok) = Handle::new(tok) else { return false };
        GetTokenInformation(tok.raw(), TokenElevation, Some(&mut el as *mut _ as _), size_of_val(&el) as u32, &mut n).is_ok() && el.TokenIsElevated != 0
    }
}
/// As últimas 13 linhas (a última costuma ser vazia: o arquivo termina em quebra).
fn tail(s: &str) -> &str { s.rmatch_indices('\n').nth(12).map_or(s, |(i, _)| &s[i + 1..]) }
fn keys_report() -> String {
    let (log, on) = (hotkeys::log_path(), |k: &str| if reg::read_bool(k, true) { "ligado" } else { "DESLIGADO" });
    let text = std::fs::read(&log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    [format!("Vizu {VERSION}  ·  edição: {}", if reg::edition() == Edition::Lite { "Lite" } else { "Vizu/Ultra" }),
        format!("Vizu rodando agora: {}", if win::find(w!("VizuWnd")).is_some() { "sim" } else { "NÃO (abra o Vizu ou reinicie o computador)" }),
        format!("Ver com a barra de espaço: {}  ·  Menu do Alt: {}", on("SpacePreview"), on("AltButtons")),
        format!("Iniciar com o Windows: {}", if autostart::enabled() { "sim" } else { "não" }),
        format!("Este processo como administrador: {}", if elevated() { "sim" } else { "não" }),
        "".into(), format!("Últimas linhas do registro do teclado ({}):", log.display()),
        if text.is_empty() { "(vazio: o Vizu ainda não registrou nada)\r\n".into() } else { tail(&text).to_string() },
        "Para testar: abra uma pasta, clique num arquivo, aperte Espaço e segure Alt; depois rode o diagnóstico de novo.".into(),
        "\"lista=SIM\" e \"espaço=ligado\" com o arquivo selecionado = o Vizu viu a lista. \"ERRO\" = outro programa usa o Espaço.".into(),
        "Ctrl+C copia este texto.\r\n".into()].join("\r\n")
}
/// Diagnóstico do teclado: por que o Espaço ou o Alt não respondem; o registro é hotkeys::log_path().
pub fn keys() -> Res<()> { show(&keys_report(), "Vizu — diagnóstico do teclado"); Ok(()) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn textos() {
        let log: String = (1..=20).map(|i| format!("linha {i}\r\n")).collect();
        assert!(tail(&log).starts_with("linha 9\r\n") && tail("a\nb") == "a\nb");
        let _com = vizu_core::win::Com::sta();
        let p = std::env::temp_dir().join("vizu-diag-não existe.psd");
        let r = file_report(&p);
        assert!(r.contains("Extensão: .psd  ·  tratada pelo Vizu: sim") && r.contains("Abrir arquivo: FALHOU") && !r.contains("Render (página 2)"), "{r}");
        std::fs::write(&p, b"8BPS\0\x01xx").unwrap();
        let r = file_report(&p);
        let _ = std::fs::remove_file(&p);
        assert!(r.contains("Abrir arquivo: OK") && r.contains("Começo do arquivo: 8BPS") && r.contains("RenderFile"), "{r}");
        assert!(keys_report().contains("Menu do Alt: "));
    }
}
