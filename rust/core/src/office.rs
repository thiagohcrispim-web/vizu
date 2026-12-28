//! Word, Excel e PowerPoint para PDF (Office ou LibreOffice instalado). Fonte: Office.h. Dono: A.
use crate::{error::Res, not_ported, text::ext_of};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum App { Word, Excel, PowerPoint }
pub fn app_for(p: &Path) -> Option<App> {
    const WORD: &[&str] = &[".doc", ".docx", ".docm", ".dot", ".dotx", ".dotm", ".rtf", ".odt"];
    const EXCEL: &[&str] = &[".xls", ".xlsx", ".xlsm", ".xlsb", ".xlt", ".xltx", ".ods"];
    const PPT: &[&str] = &[".ppt", ".pptx", ".pptm", ".pps", ".ppsx", ".pot", ".potx", ".odp"];
    let e = ext_of(p);
    [(WORD, App::Word), (EXCEL, App::Excel), (PPT, App::PowerPoint)].into_iter().find(|(l, _)| l.contains(&e.as_str())).map(|x| x.1)
}
pub fn is_office_doc(p: &Path) -> bool { app_for(p).is_some() }
pub fn to_pdf(_src: &Path, _pdf: &Path) -> Res<()> { Err(not_ported!("office::to_pdf")) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extensoes() {
        for (f, a) in [("a.DOCX", Some(App::Word)), ("b.ods", Some(App::Excel)), ("c.pps", Some(App::PowerPoint)), ("d.pdf", None)] { assert_eq!(app_for(Path::new(f)), a); }
    }
}
