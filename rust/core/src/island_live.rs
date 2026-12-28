//! Regras puras da ilha: o que mostrar, alvos de arrastar e encaixe na borda. Fonte: IslandLive.h. Dono: B.

/// A ordem é a gravada em IslandEdge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Edge { Top, Bottom, Left, Right }
/// `pos`: 0 a 1000 ao longo da borda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place { pub edge: Edge, pub pos: i32 }
