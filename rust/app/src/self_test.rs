//! Fonte: Vizu.cpp 5893-5947 (autoteste na abertura; DiagContext está no main.rs). Dono: D.
use crate::app;
use vizu_core::{canvas::Canvas, diag, error::{Error, Res}, fonts, reg, ui::{rect, rgb, Painter, Tokens, LEFT, NORMAL}, update, VERSION};
use windows::{core::PCWSTR, Win32::{Graphics::{Direct2D::Common::D2D1_COLOR_F, DirectWrite::DWRITE_FONT_STYLE_NORMAL}, System::{LibraryLoader::*, SystemInformation::GetTickCount}}};

/// false: a superfície saiu vazia, o centro do cartão precisa ter cor.
fn draw() -> Res<bool> {
    let (cv, th) = (Canvas::new(160, 120)?, app::theme());
    unsafe { cv.rt.Clear(Some(&D2D1_COLOR_F::default())); }
    let p = Painter::new(&cv.rt, &th, 1.0)?;
    p.fill(rect(10.0, 10.0, 150.0, 110.0), Tokens::R_CARD, rgb(0xFF6633));
    p.fill(rect(20.0, 20.0, 60.0, 40.0), Tokens::R_CHIP * 0.5, rgb(0x111111));
    p.stroke(rect(70.0, 20.0, 140.0, 44.0), Tokens::R_CONTROL, rgb(0xFFFFFF), 2.0);
    p.text("Vizu 123", rect(20.0, 60.0, 150.0, 100.0), 16.0, rgb(0xFFFFFF), NORMAL, LEFT);
    drop(p);
    let d = cv.finish()?;
    let px = &d.pixels()[100 * d.stride() + 140 * 4..][..4];
    Ok(px[3] > 0 && px[..3].iter().any(|&c| c > 0))
}
/// A versão do arquivo (VERSIONINFO) é a mesma que a atualização usa? A 19.5 dizia 9.14.5 e atualizava sem fim.
fn version_ok() -> bool {
    let data = unsafe {
        let r = FindResourceW(None, PCWSTR(1 as _), PCWSTR(16 as _) /* RT_VERSION */);
        if r.is_invalid() { return false; }
        let Ok(g) = LoadResource(None, r) else { return false };
        let p = LockResource(g) as *const u8;
        if p.is_null() { return false; }
        std::slice::from_raw_parts(p, SizeofResource(None, r) as usize)
    };
    file_version(data).is_some_and(|v| update::compare(&v, VERSION).is_eq())
}
fn file_version(data: &[u8]) -> Option<String> {
    let at = |i: usize| data.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")));
    let i = (0..data.len()).step_by(4).find(|&i| at(i) == Some(0xFEEF04BD))?;
    let (ms, ls) = (at(i + 8)?, at(i + 12)?);
    Some(format!("{}.{}.{}", ms >> 16, ms & 0xFFFF, ls >> 16))
}

/// Confere desenho, registro, versão e fontes; grava no erros.log. Devolve o resumo ("desenho1=ok ...").
pub fn run() -> String {
    let (mut out, mut failed) = (String::new(), vec![]);
    for name in ["desenho1", "desenho2"] { // duas superfícies seguidas, com formas do mesmo tamanho
        let r = draw();
        out += name;
        out += &match &r { Ok(true) => "=ok ".into(), Ok(false) => "=vazio ".into(), Err(Error::Win(e)) => format!("=falhou(0x{:08X}) ", e.code().0), Err(_) => "=sem-superficie ".into() };
        if !matches!(r, Ok(true)) { failed.push(name); }
    }
    let v = unsafe { GetTickCount() } | 1; // gravar e ler de volta
    let ok = reg::write_dword("SelfTest", v) && reg::read_dword("SelfTest", 0) == v;
    out += if ok { "registro=ok " } else { failed.push("registro"); "registro=falhou " };
    out += if version_ok() { "versao=ok " } else { failed.push("versao"); "versao=diferente " };
    out += if fonts::format("Inter", NORMAL, DWRITE_FONT_STYLE_NORMAL, 12.0).is_ok() { "fonte=ok" } else { failed.push("fonte"); "fonte=falhou" };
    diag::log(&format!("autoteste: {out}"));
    for f in &failed {
        diag::log(&format!("autoteste falhou: {f}"));
        if diag::consent() && diag::first_today(&format!("autoteste|{f}")) { diag::send(diag::report("autoteste", f, "", &out)); }
    }
    if failed.is_empty() { out } else { out + " (FALHOU)" }
}

#[cfg(test)]
mod tests {
    #[test]
    fn autoteste() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        let _com = vizu_core::win::Com::sta();
        assert_eq!(super::run(), "desenho1=ok desenho2=ok registro=ok versao=ok fonte=ok");
        let mut d = vec![0u8; 8];
        for v in [0xFEEF04BDu32, 0x10000, 20 << 16 | 4, 7 << 16] { d.extend(v.to_le_bytes()); }
        assert_eq!(super::file_version(&d).as_deref(), Some("20.4.7"));
        assert!(super::file_version(&d[..16]).is_none());
    }
}
