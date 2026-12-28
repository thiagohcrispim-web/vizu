//! Regras puras da ilha: o que mostrar, alvos de arrastar e encaixe na borda. Fonte: IslandLive.h. Dono: B.

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind { #[default] None, Clock, Focus, Event, Music, Rec, Job, /** Aviso de poucos segundos: passa na frente de tudo. */ Claude }

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    /// Gravando ou salvando o vídeo.
    pub rec: bool,
    /// Conversão em andamento.
    pub conv: bool,
    /// Foco ou pausa contando.
    pub focus: bool,
    /// Minutos até o próximo compromisso da próxima hora.
    pub event: Option<i64>,
    /// Tocando, ou pausada há menos de 1 minuto.
    pub music: bool,
}
/// Primeiro o que a pessoa não pode esquecer ligado, depois o que tem hora, por último o que é só companhia.
pub fn pick(a: &Activity) -> Kind {
    if a.rec { Kind::Rec } else if a.conv { Kind::Job } else if a.focus { Kind::Focus } else if a.event.is_some_and(|e| e <= 15) { Kind::Event }
    else if a.music { Kind::Music } else if a.event.is_some() { Kind::Event } else { Kind::Clock }
}

// Alvos ao arrastar, da esquerda para a direita: 0 é Guardar, 1 em diante são os formatos. Medidas a partir da borda esquerda da ilha.
pub const TILE_PAD: f32 = 14.0;
pub const TILE_GAP: f32 = 10.0;
/// (esquerda, direita)
pub fn drop_tile(i: usize, formats: usize, w: f32) -> (f32, f32) {
    let inner = w - 2.0 * TILE_PAD;
    let keep = if formats > 1 { inner * 0.3 } else { (inner - TILE_GAP) / 2.0 }; // muitos formatos: Guardar cede espaço
    if i == 0 { return (TILE_PAD, TILE_PAD + keep); }
    let each = (inner - keep - TILE_GAP * formats as f32) / formats as f32;
    let x = TILE_PAD + keep + TILE_GAP + (i - 1) as f32 * (each + TILE_GAP);
    (x, x + each)
}
/// Fora dos formatos vale Guardar: errar a mira nunca converte. O vão entre dois formatos é dividido ao meio.
pub fn drop_at(x: f32, y: f32, w: f32, h: f32, formats: usize) -> usize {
    if y < TILE_PAD || y > h - TILE_PAD { return 0; }
    (1..=formats).find(|&i| {
        let (l, r) = drop_tile(i, formats, w);
        x >= l - if i > 1 { TILE_GAP / 2.0 } else { 0.0 } && x < r + if i < formats { TILE_GAP / 2.0 } else { 0.0 }
    }).unwrap_or(0)
}

/// A ordem é a gravada em IslandEdge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Edge { Top, Bottom, Left, Right }
impl Edge { /** Encostada num lado do monitor. */ pub fn side(self) -> bool { matches!(self, Self::Left | Self::Right) } }
/// `pos`: 0 a 1000 ao longo da borda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place { pub edge: Edge, pub pos: i32 }

/// A borda mais perto de (x, y) numa área de w por h. Perto do meio da borda, encaixa no meio.
pub fn snap(w: f32, h: f32, x: f32, y: f32, magnet: f32) -> Place {
    let mut best = (Edge::Top, y);
    for (e, d) in [(Edge::Bottom, h - y), (Edge::Left, x), (Edge::Right, w - x)] { if d < best.1 { best = (e, d); } }
    let edge = best.0;
    let (len, a) = if edge.side() { (h, y) } else { (w, x) };
    if len <= 0.0 || (a - len / 2.0).abs() < magnet { return Place { edge, pos: 500 }; }
    Place { edge, pos: ((a / len * 1000.0 + 0.5) as i32).clamp(0, 1000) }
}

#[cfg(test)]
mod tests { // tests/island_tests.cpp
    use super::*;
    #[test]
    fn prioridade() {
        let mut a = Activity::default();
        let mut check = |f: &dyn Fn(&mut Activity), want, what| { f(&mut a); assert_eq!(pick(&a), want, "{what}"); };
        check(&|_| {}, Kind::Clock, "nada acontecendo: relógio");
        check(&|a| a.event = Some(60), Kind::Event, "compromisso na próxima hora");
        check(&|a| a.music = true, Kind::Music, "música vence compromisso distante");
        check(&|a| a.event = Some(16), Kind::Music, "16 minutos ainda é distante");
        check(&|a| a.event = Some(15), Kind::Event, "15 minutos vence a música");
        check(&|a| a.event = Some(0), Kind::Event, "começando agora");
        check(&|a| a.focus = true, Kind::Focus, "foco vence compromisso");
        check(&|a| a.conv = true, Kind::Job, "conversão vence foco");
        check(&|a| a.rec = true, Kind::Rec, "gravação vence tudo");
        assert_eq!(pick(&Activity { rec: true, ..Default::default() }), Kind::Rec);
        assert_eq!(pick(&Activity { music: true, ..Default::default() }), Kind::Music);
    }
    #[test]
    fn encaixe() {
        use Edge::*;
        for (w, h, x, y, edge, pos, what) in [
            (1920.0, 1040.0, 960.0, 5.0, Top, 500, "meio do topo"), (1920.0, 1040.0, 980.0, 5.0, Top, 500, "quase no meio: encaixa"), (1920.0, 1040.0, 480.0, 5.0, Top, 250, "um quarto do topo"),
            (1920.0, 1040.0, 1440.0, 1030.0, Bottom, 750, "base"), (1920.0, 1040.0, 10.0, 260.0, Left, 250, "esquerda"), (1920.0, 1040.0, 1915.0, 780.0, Right, 750, "direita"),
            (1920.0, 1040.0, 2500.0, 1500.0, Right, 1000, "fora da tela, no canto"), (1920.0, 1040.0, -300.0, -5.0, Left, 0, "fora da tela, canto de cima"), (0.0, 0.0, 0.0, 0.0, Top, 500, "monitor sem tamanho"),
        ] { assert_eq!(snap(w, h, x, y, 24.0), Place { edge, pos }, "{what}"); }
    }
    #[test]
    fn alvos() {
        const W: f32 = 600.0;
        const H: f32 = 166.0;
        for f in [1, 4] { for i in 0..=f {
            let (l, r) = drop_tile(i, f, W);
            assert!(drop_at((l + r) / 2.0, H / 2.0, W, H, f) == i && r - l >= 60.0, "alvo {i} de {f}");
            assert!(if i < f { r < drop_tile(i + 1, f, W).0 } else { r <= W - TILE_PAD + 0.01 }, "alvo {i} de {f} invade o vizinho");
        } }
        for y in [2.0, H - 2.0] { assert_eq!(drop_at(400.0, y, W, H, 4), 0, "beirada converteu"); }
        assert_eq!(drop_at(400.0, H / 2.0, W, H, 0), 0, "converteu o que não converte");
    }
}
