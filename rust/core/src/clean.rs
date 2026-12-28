//! Limpeza: o que pode sair, medição e exclusão segura. Fonte: Clean.h. Dono: C.
//! Discos e textos de tamanho já estão em `disks.rs`.
use crate::{error::Res, not_ported};
use std::time::Duration;

/// Pede para o programa fechar e espera (widget de desempenho). false = continuou aberto.
pub fn close_program(_exe: &str, _timeout: Duration) -> Res<bool> { Err(not_ported!("clean::close_program")) }
