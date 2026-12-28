//! Juntar, separar e extrair páginas de PDF sem perder texto nem vetores. Fonte: PdfEdit.h. Dono: A (parse_range já portado).
use crate::{error::Res, not_ported};
use std::path::Path;

/// PDF aberto para copiar páginas.
#[derive(Debug)]
pub struct File { pages: Vec<u32> }
impl File {
    pub fn load(_path: &Path) -> Res<Self> { Err(not_ported!("pdf_edit::File::load")) }
    pub fn page_count(&self) -> usize { self.pages.len() }
}
pub struct Part<'a> { pub file: &'a File, pub pages: Vec<usize> }

/// PDF novo com as páginas pedidas, na ordem. Não sobrescreve arquivo existente.
pub fn assemble(_parts: &[Part], _out: &Path) -> Res<()> { Err(not_ported!("pdf_edit::assemble")) }

/// Como o `_wtoi`: espaços, sinal, dígitos; o que vier depois é ignorado; sem número = 0.
fn wtoi(s: &str) -> i32 {
    let t = s.trim_start();
    let (neg, t) = match t.as_bytes().first() { Some(b'-') => (true, &t[1..]), Some(b'+') => (false, &t[1..]), _ => (false, t) };
    let n = t.bytes().take_while(u8::is_ascii_digit).fold(0i32, |n, c| n.saturating_mul(10).saturating_add((c - b'0') as i32));
    if neg { -n } else { n }
}
/// "1-3, 5; 8-" -> índices de 0. Vazio = todas; o que passa do fim é ignorado.
pub fn parse_range(s: &str, count: usize) -> Vec<usize> {
    let count_i = count as i32;
    if s.chars().all(|c| matches!(c, ' ' | ',' | ';')) { return (0..count).collect(); }
    let mut out = vec![];
    for part in s.split([',', ';']) {
        let (a, b) = match part.split_once('-') {
            None => { let n = wtoi(part); (n, n) }
            Some((a, rest)) => (match wtoi(a) { 0 => 1, n => n }, if rest.trim_matches(' ').is_empty() { count_i } else { wtoi(rest) }),
        };
        out.extend((a.max(1)..=b.min(count_i)).map(|i| i as usize - 1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intervalos() {
        assert_eq!(parse_range("", 3), [0, 1, 2]);
        assert_eq!(parse_range(" , ;", 2), [0, 1]);
        assert_eq!(parse_range("1-3, 5", 9), [0, 1, 2, 4]);
        assert_eq!(parse_range("8-;2", 9), [7, 8, 1]);
        assert_eq!(parse_range("-2", 9), [0, 1]);
        assert_eq!(parse_range("3-1,99,x,0", 9), [] as [usize; 0]);
        assert_eq!(parse_range("2-9999999999", 4), [1, 2, 3]);
    }
}
