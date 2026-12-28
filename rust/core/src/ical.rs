//! Lê calendário iCal (RFC 5545), sem Windows nem internet. Fonte: Ical.h. Dono: B.
use crate::{error::Res, not_ported};

pub const HOST: &str = "calendar.google.com";
/// Só o endereço iCal do Google por https: devolve o caminho. Ok(None) = link que não serve.
pub fn link_path(_link: &str) -> Res<Option<String>> { Err(not_ported!("ical::link_path")) }
