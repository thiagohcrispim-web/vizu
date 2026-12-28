// fonts.rs - Inter e Space Grotesk embutidas no Vizu.exe (RCDATA 40-45): desenho igual em qualquer PC, sem instalar fontes.
use crate::{text::lower, win};
use std::cell::RefCell;
use windows::{core::{w, Interface, Result, BOOL}, Win32::{Foundation::E_FAIL, Graphics::DirectWrite::*}};

const RESOURCES: std::ops::RangeInclusive<u16> = 40..=45; // ver Vizu.rc

thread_local! {
    // Factory compartilhado e só as fontes do Vizu, com os nomes em minúsculas. Um por thread (COM sem Send no crate).
    static DW: RefCell<Option<IDWriteFactory>> = const { RefCell::new(None) };
    static OURS: RefCell<Option<Option<(IDWriteFontCollection, Vec<String>)>>> = const { RefCell::new(None) };
}

/// O factory do DirectWrite desta thread.
pub fn dwrite() -> Result<IDWriteFactory> {
    if let Some(f) = DW.with_borrow(Clone::clone) { return Ok(f); }
    let f: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
    // O dwrite do wine se perde quando duas threads criam e soltam a coleção do sistema ao mesmo tempo: nos testes ela nasce uma vez e fica.
    #[cfg(test)]
    {
        static WARM: std::sync::Once = std::sync::Once::new();
        WARM.call_once(|| { let mut c = None; let _ = unsafe { f.GetSystemFontCollection(&mut c, false) }; std::mem::forget((f.clone(), c)); });
    }
    DW.set(Some(f.clone()));
    Ok(f)
}
/// Solta o que esta thread guardou (chamado pelo `Com` mais de fora).
pub(crate) fn release_thread() { drop((OURS.take(), DW.take())); }

fn load() -> Result<(IDWriteFontCollection, Vec<String>)> {
    unsafe {
        let f5: IDWriteFactory5 = dwrite()?.cast()?;
        let loader = f5.CreateInMemoryFontFileLoader()?;
        f5.RegisterFontFileLoader(&loader)?;
        let builder = f5.CreateFontSetBuilder()?;
        for id in RESOURCES {
            let data = win::resource(id).ok_or(E_FAIL)?;
            builder.AddFontFile(&loader.CreateInMemoryFontFileReference(&f5, data.as_ptr() as _, data.len() as u32, None)?)?;
        }
        let coll = f5.CreateFontCollectionFromFontSet(&builder.CreateFontSet()?)?;
        let mut names = Vec::new();
        for i in 0..coll.GetFontFamilyCount() {
            let n = coll.GetFontFamily(i)?.GetFamilyNames()?;
            let mut b = vec![0u16; n.GetStringLength(0)? as usize + 1];
            n.GetString(0, &mut b)?;
            names.push(lower(&crate::text::from_wide(&b)));
        }
        Ok((coll.cast()?, names))
    }
}
/// A coleção embutida, se `family` estiver nela; senão None (use a do sistema).
pub fn collection_for(family: &str) -> Option<IDWriteFontCollection> {
    if OURS.with_borrow(|o| o.is_none()) {
        let r = load();
        if let Err(e) = &r { crate::diag_hr!("fontes embutidas não carregaram", e); }
        OURS.set(Some(r.ok()));
    }
    let name = lower(family);
    OURS.with_borrow(|o| o.as_ref()?.as_ref().filter(|(_, n)| n.contains(&name)).map(|(c, _)| c.clone()))
}
/// Embutida ou instalada no Windows?
pub fn exists(family: &str) -> bool {
    if collection_for(family).is_some() { return true; }
    unsafe {
        let mut c = None;
        let (mut i, mut ok) = (0, BOOL(0));
        dwrite().is_ok_and(|f| f.GetSystemFontCollection(&mut c, false).is_ok())
            && c.is_some_and(|c| c.FindFamilyName(&crate::text::hs(family), &mut i, &mut ok).is_ok()) && ok.as_bool()
    }
}
/// Formato de texto com a família certa (embutida ou do sistema). `size` em pixels.
pub fn format(family: &str, weight: DWRITE_FONT_WEIGHT, style: DWRITE_FONT_STYLE, size: f32) -> Result<IDWriteTextFormat> {
    let coll = collection_for(family);
    unsafe { dwrite()?.CreateTextFormat(&crate::text::hs(family), coll.as_ref(), weight, style, DWRITE_FONT_STRETCH_NORMAL, size, w!("pt-br")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embutidas() {
        for f in ["Inter", "INTER", "Space Grotesk"] { assert!(collection_for(f).is_some(), "{f}"); }
        assert!(collection_for("Arial").is_none());
        assert!(!exists("Fonte Que Não Existe"));
        assert!(format("Inter", DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, 14.0).is_ok());
    }
}
