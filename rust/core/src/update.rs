//! Procura e baixa versão nova. Fonte: Update.h. Dono: D (compare já portado).
use crate::{error::Res, not_ported};
use std::{cmp::Ordering, path::PathBuf};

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
/// Última versão publicada (latest.json). Sem SHA-256 não há atualização. Bloqueia: chame de outra thread.
pub fn latest() -> Res<Release> { Err(not_ported!("update::latest")) }
/// Baixa para a pasta temporária e confere o SHA-256. `tell`: 0 a 100.
pub fn download(_r: &Release, _tell: &mut dyn FnMut(u32)) -> Res<PathBuf> { Err(not_ported!("update::download")) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versoes() {
        for (a, b, o) in [("v20.3.1", "20.3.1", Ordering::Equal), ("9.14.5", "20.0", Ordering::Less), ("20.10", "20.9.9", Ordering::Greater), ("", "0.0.1", Ordering::Less), ("1.x", "1.0", Ordering::Equal)] { assert_eq!(compare(a, b), o, "{a} {b}"); }
    }
}
