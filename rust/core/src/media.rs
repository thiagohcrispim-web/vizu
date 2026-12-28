//! Motor de música (GlobalSystemMediaTransportControls). Fonte: Media.inc.h. Dono: B.
use crate::{error::Res, not_ported};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Commands { pub play: bool, pub pause: bool, pub toggle: bool, pub next: bool, pub prev: bool, pub seek: bool }
/// BGRA pré-multiplicado, lado maior até 256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover { pub w: u32, pub h: u32, pub bgra: Vec<u8> }
#[derive(Debug, Clone, Default)]
pub struct Player {
    /// AppUserModelId (Spotify.exe, MSEdge).
    pub app: String, pub title: String, pub artist: String, pub album: String, pub playing: bool,
    /// Em 100 ns; duração 0 = desconhecida.
    pub position: i64, pub duration: i64,
    pub can: Commands, pub cover: Option<Arc<Cover>>,
}
#[derive(Debug, Clone, Default)]
pub struct Snapshot { pub players: Vec<Player>, pub current: Option<usize> }
impl Snapshot { pub fn now(&self) -> Option<&Player> { self.current.and_then(|i| self.players.get(i)) } }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd { Toggle, Play, Pause, Next, Prev, Seek(i64) }

/// Uma leitura só, sem o motor ligado (atalho Tocar/pausar). `app` vazio = o player atual do Windows.
pub fn send_once(_app: &str, _cmd: Cmd) -> Res<()> { Err(not_ported!("media::send_once")) }
