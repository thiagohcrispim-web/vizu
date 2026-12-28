//! O desenho do menu circular (RingBitmap, Vizu.cpp 2001-2282): disco esculpido pixel a pixel e, por cima, os textos e o centro.
use super::{Item, Side};
use std::{cell::RefCell, collections::HashMap, f32::consts::PI, path::{Path, PathBuf}};
use vizu_core::{canvas::{self, Canvas}, config::cfg, dib::Dib, error::Res, text::hp, ui::*};
use windows::Win32::{Graphics::{Direct2D::{Common::*, *}, DirectWrite::DWRITE_MEASURING_MODE_NATURAL, Imaging::*}, Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES, UI::{Shell::*, WindowsAndMessaging::*}};
use windows_numerics::{Matrix3x2, Vector2};

/// Tudo o que o desenho precisa saber.
pub struct Look<'a> {
    pub sides: &'a [Side], pub side: usize,
    /// Fatia acesa; -1 = centro, -2 = nada.
    pub hot: i32,
    pub launch: bool, pub files: usize, pub s: f32,
    /// Escala da entrada e da saída, e o brilho da fatia que acabou de acender (0 a 1).
    pub zoom: f32, pub hot_k: f32,
}
pub const SIZE: f32 = 400.0;
pub const INNER: f32 = 64.0;
pub const OUTER: f32 = 180.0;

type Rgb = [f32; 3];
fn split(c: u32) -> Rgb { [(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32] }
fn blend(c: &mut Rgb, to: Rgb, k: f32) { let k = k.clamp(0.0, 1.0); for i in 0..3 { c[i] += (to[i] - c[i]) * k; } }
fn dim(c: &mut Rgb, k: f32) { for v in c { *v *= k; } }

/// Materiais de cada tema: disco, borda, vincos ou linhas, centro e a fatia ativa.
#[derive(Clone, Copy)]
struct Style {
    disc: [Rgb; 2], alpha: f32, rim: (Rgb, f32), creases: bool, line: Option<f32>, plate: Rgb, shade: (Rgb, f32), well: [Rgb; 2], well_rim: (Rgb, f32),
    hot: Rgb, hot_in: f32, hot_out: f32, edge: (Rgb, f32), halo: (Rgb, f32),
}
const DARK: Style = Style {
    disc: [[30.0, 30.0, 33.0], [5.0, 5.0, 6.0]], alpha: 0.98, rim: ([160.0, 160.0, 168.0], 0.45), creases: true, line: None, plate: [20.0, 20.0, 22.0], shade: ([0.0; 3], 0.55),
    well: [[28.0, 28.0, 30.0], [2.0, 2.0, 3.0]], well_rim: ([70.0, 70.0, 74.0], 0.5),
    hot: [74.0, 79.0, 87.0], hot_in: 0.95, hot_out: 0.45, edge: ([154.0, 161.0, 173.0], 0.35), halo: ([0.0; 3], 0.0), // fatia ativa no grafite da Vizu
};
const LIGHT: Style = Style {
    disc: [[251.0, 251.0, 252.0], [220.0, 222.0, 227.0]], alpha: 1.0, rim: ([255.0; 3], 1.0), creases: false, line: Some(0.22), plate: [236.0, 238.0, 241.0], shade: ([30.0, 34.0, 50.0], 0.06),
    well: [[255.0; 3], [227.0, 229.0, 234.0]], well_rim: ([0.0; 3], 0.06), hot: [255.0; 3], hot_in: 1.0, hot_out: 0.55, edge: ([0.0; 3], 0.0), halo: ([30.0, 34.0, 50.0], 0.11),
};
/// Vizu Classic: Ardósia chapada, divisórias finas, fatia ativa laranja sólida.
const CLASSIC: Style = Style {
    disc: [[74.0, 79.0, 87.0]; 2], alpha: 1.0, rim: ([92.0, 100.0, 114.0], 0.0), creases: false, line: Some(1.0), plate: [35.0, 39.0, 46.0], shade: ([0.0; 3], 0.0),
    well: [[35.0, 39.0, 46.0]; 2], well_rim: ([92.0, 100.0, 114.0], 0.0), hot: [255.0, 102.0, 51.0], hot_in: 1.0, hot_out: 1.0, edge: ([0.0; 3], 0.0), halo: ([0.0; 3], 0.0),
};
fn windows_theme() -> bool { ThemeMode::from_id(cfg().theme_mode) == ThemeMode::Windows }
fn style(th: &Theme) -> Style {
    let n = split(neon_color());
    let mut st = if th.neon { Style { rim: ([140.0, 140.0, 150.0], 0.6), hot: n, hot_out: 0.10, edge: (n.map(|v| v + (255.0 - v) * 0.3), 0.85), halo: (n, 0.20), ..DARK } }
        else if th.classic { CLASSIC } else if th.dark { DARK } else { LIGHT };
    if windows_theme() && !th.classic {
        let a = split(system_accent());
        st.hot = a;
        if th.dark { (st.hot_in, st.hot_out, st.edge) = (0.62, 0.14, (a, 0.45)); } else { (st.hot_in, st.hot_out, st.halo) = (0.34, 0.08, (a, 0.14)); }
    }
    st
}

/// O disco, em PBGRA: vincos entre as fatias, centro rebaixado e a fatia ativa em vidro com cantos arredondados.
fn sculpt(size: u32, l: &Look, th: &Theme) -> Vec<u32> {
    let (s, c, r_in, r_out, count, st) = (l.s, size as f32 / 2.0, INNER * l.s, OUTER * l.s, l.sides[l.side].items.len(), style(th));
    let step = 2.0 * PI / count.max(1) as f32;
    let hot = (l.hot >= 0).then(|| { let a = -PI / 2.0 - step / 2.0 + l.hot as f32 * step; (a, a + step) });
    let well = if th.classic { r_in + 3.5 * s } else { r_in - 6.0 * s }; // raio do centro (Classic: 60/160 do disco, como no protótipo)
    let line_col = if th.classic { [92.0, 100.0, 114.0] } else { [40.0, 44.0, 60.0] };
    let pixel = |dx: f32, dy: f32, r: f32| -> u32 {
        let ang = dy.atan2(dx);
        let t = (0.5 + 0.35 * (dy / r_out) + 0.15 * (dx / r_out)).clamp(0.0, 1.0);
        let (mut c, mut a) = (st.disc[0], st.alpha);
        blend(&mut c, st.disc[1], t);
        let rim = (r - (r_out - s)).abs();
        if rim < 1.3 * s { blend(&mut c, st.rim.0, (1.0 - rim / (1.3 * s)) * st.rim.1 * (0.25 + 0.75 * (0.5 - 0.5 * dy / r.max(1.0)))); }
        let turn = ang + PI / 2.0 + step / 2.0 + 8.0 * PI;
        let rel0 = turn % step; // posição dentro da fatia
        if count > 1 && r > well {
            let da = rel0.min(step - rel0) * r;
            let boundary = (turn / step + 0.5).floor() as i32 % count as i32;
            let near_hot = hot.is_some() && (boundary == l.hot || boundary == (l.hot + 1) % count as i32);
            if st.creases { // vinco afilado
                let rel = (r - well) / ((r_out - well) * 0.55);
                if rel < 1.0 { let w = 4.0 * s * (1.0 - rel) + 0.6 * s; dim(&mut c, 1.0 - (-(da * da) / (w * w)).exp() * (1.0 - rel * rel) * 0.75); }
            }
            if let Some(line) = st.line.filter(|_| !near_hot) { // linha fina que some em direção à borda
                let (r0, r1) = if th.classic { (well + 9.0 * s, r_out - 9.0 * s) } else { (well + 12.0 * s, r_out - 14.0 * s) };
                if r > r0 && r < r1 && da < 0.7 * s { blend(&mut c, line_col, line * if th.classic { 1.0 } else { 1.0 - (r - r0) / (r1 - r0) } * (1.0 - da / (0.7 * s))); }
            }
        }
        // centro rebaixado
        if !th.classic && r < well + 14.0 * s && r >= well { blend(&mut c, st.shade.0, st.shade.1 * (1.0 - (r - well) / (14.0 * s))); }
        if r < well {
            let inner = well - 10.0 * s;
            if r >= inner { c = st.plate; } else { c = st.well[0]; blend(&mut c, st.well[1], (r / inner).powi(3)); }
            if (r - inner).abs() < s { blend(&mut c, st.well_rim.0, st.well_rim.1); }
        }
        if let Some((h0, h1)) = hot { // fatia ativa
            let (ri, ro, gap, rad) = if th.classic { (well + 3.5 * s, r_out - 3.5 * s, 1.2 * s, 3.5 * s) } else { (well + 16.0 * s, r_out - 12.0 * s, 4.0 * s, 11.0 * s) };
            let (mut d0, mut d1) = (r * (ang - h0).sin() - gap, r * (h1 - ang).sin() - gap);
            if (ang - (h0 + h1) / 2.0).cos() < 0.0 { (d0, d1) = (-999.0, -999.0); }
            let (ex, ey) = (d0.min(d1), (r - ri).min(ro - r));
            let (qx, qy) = (rad - ex, rad - ey);
            let dist = if qx > 0.0 && qy > 0.0 && ex.min(ey) > -999.0 { rad - (qx * qx + qy * qy).sqrt() } else { ex.min(ey) };
            let cover = (dist + 0.5).clamp(0.0, 1.0); // borda da fatia suavizada, senão fica serrilhada
            if cover > 0.0 {
                let (c0, a0) = (c, a);
                let al = (st.hot_out + (st.hot_in - st.hot_out) * (1.0 - (r - ri) / (ro - ri)).max(0.0).powi(2)) * l.hot_k;
                blend(&mut c, st.hot, al);
                if th.neon { dim(&mut c, 0.92); }
                a = a.max(0.99);
                if st.edge.1 > 0.0 && dist < 1.4 * s { blend(&mut c, st.edge.0, (1.0 - dist.max(0.0) / (1.4 * s)) * st.edge.1); }
                for i in 0..3 { c[i] = c0[i] + (c[i] - c0[i]) * cover; }
                a = a0 + (a - a0) * cover;
            }
            if cover < 1.0 && st.halo.1 > 0.0 && dist > -16.0 * s && dist <= 0.0 { let k = 1.0 + dist / (16.0 * s); blend(&mut c, st.halo.0, k * k * st.halo.1); }
        }
        // granulado fino
        let mut n = ((dx + 1000.0) as u32).wrapping_mul(73856093) ^ ((dy + 1000.0) as u32).wrapping_mul(19349663);
        n ^= n >> 13; n = n.wrapping_mul(0x5bd1e995); n ^= n >> 15;
        let grain = ((n & 255) as f32 / 255.0 - 0.5) * if st.line.is_some() { 2.5 } else { 5.0 };
        a *= (r_out + 0.5 - r).clamp(0.0, 1.0);
        let [r, g, b] = c.map(|v| ((v + grain).clamp(0.0, 255.0) * a) as u32);
        ((a * 255.0) as u32) << 24 | r << 16 | g << 8 | b
    };
    let mut px = vec![0u32; (size * size) as usize];
    for (i, out) in px.iter_mut().enumerate() {
        let (dx, dy) = ((i as u32 % size) as f32 + 0.5 - c, (i as u32 / size) as f32 + 0.5 - c);
        let r = (dx * dx + dy * dy).sqrt();
        if r <= r_out + 1.0 { *out = pixel(dx, dy, r); }
    }
    px
}

/// Ícone do programa. Fica guardado: o menu redesenha a cada quadro da animação.
fn exe_icon(exe: &Path, px: i32) -> Option<IWICBitmap> {
    thread_local! { static CACHE: RefCell<HashMap<(PathBuf, i32), IWICBitmap>> = RefCell::default(); }
    let key = (exe.to_path_buf(), px);
    if let Some(b) = CACHE.with_borrow(|c| c.get(&key).cloned()) { return Some(b); }
    unsafe {
        let mut hi = HICON::default();
        if SHDefExtractIconW(&hp(exe), 0, 0, Some(&mut hi), None, px as u32).is_err() || hi.is_invalid() {
            let mut fi = SHFILEINFOW::default();
            if SHGetFileInfoW(&hp(exe), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut fi), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON) != 0 { hi = fi.hIcon; }
        }
        if hi.is_invalid() { return None; }
        let made = || -> windows::core::Result<IWICBitmap> {
            let f = canvas::wic()?;
            let cv = f.CreateFormatConverter()?;
            cv.Initialize(&f.CreateBitmapFromHICON(hi)?, &canvas::PBGRA32, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            f.CreateBitmapFromSource(&cv, WICBitmapCacheOnLoad)
        };
        let b = made().ok();
        let _ = DestroyIcon(hi);
        let b = b?;
        CACHE.with_borrow_mut(|c| c.insert(key, b.clone()));
        Some(b)
    }
}

/// O anel num bitmap com transparência, para a janela em camadas e para o tutorial.
pub fn picture(l: &Look, th: &Theme) -> Res<Dib> {
    let size = (SIZE * l.s) as u32;
    let cv = Canvas::new(size, size)?;
    let rt = &cv.rt;
    let (s, c, r_in, r_out) = (l.s, size as f32 / 2.0, INNER * l.s, OUTER * l.s);
    unsafe {
        rt.Clear(Some(&rgba(0, 0.0)));
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        if l.zoom < 0.999 { rt.SetTransform(&Matrix3x2 { M11: l.zoom, M12: 0.0, M21: 0.0, M22: l.zoom, M31: c - c * l.zoom, M32: c - c * l.zoom }); }
    }
    let p = Painter::new(rt, th, s)?;
    // sombra suave
    if th.dark { for i in (1..=5).rev() { p.circle(c, c + 3.0 * s, r_out + i as f32 * 3.5 * s, rgba(0, 0.07)); } }
    else { for i in (1..=12).rev() { p.circle(c, c + 5.0 * s, r_out + i as f32 * 2.2 * s, rgba(0x1E2232, 0.011)); } }
    let px = sculpt(size, l, th);
    unsafe {
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: target_props(D2D1_RENDER_TARGET_TYPE_DEFAULT).pixelFormat, dpiX: 96.0, dpiY: 96.0 };
        let disc = rt.CreateBitmap(D2D_SIZE_U { width: size, height: size }, Some(px.as_ptr() as _), size * 4, &props)?;
        rt.DrawBitmap(&disc, Some(&rect(0.0, 0.0, size as f32, size as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
    }
    items(&p, l, c, r_in, r_out);
    middle(&p, l, c, r_in);
    drop(p);
    cv.finish()
}

fn items(p: &Painter, l: &Look, c: f32, r_in: f32, r_out: f32) {
    let (s, th, side) = (p.s, p.th, &l.sides[l.side]);
    let step = 2.0 * PI / side.items.len().max(1) as f32;
    let rm = (r_in + r_out) / 2.0 + 3.0 * s;
    let bw = (rm * step * 0.95).min(96.0 * s);
    for (i, it) in side.items.iter().enumerate() {
        let (sin, cos) = (-PI / 2.0 + i as f32 * step).sin_cos();
        let (hot, cx, cy) = (i as i32 == l.hot, c + rm * cos, c + rm * sin);
        let col = rgb(match (hot, th.classic, th.neon, th.dark) {
            (true, true, ..) => 0, (true, _, _, true) => 0xFFFFFF, (true, ..) => 0x1D1D1F,
            (_, true, ..) => 0xFFFFFF, (_, _, true, _) => 0x6C6C73, (.., true) => 0x66666C, _ => 0xBDBDC3,
        });
        if hot && th.neon { // sombra escura atrás do nome, para separar do brilho
            if let Some(b) = p.brush(rgba(0, 0.035)) { for q in (1..=8).rev() { let q = q as f32; unsafe { p.rt.FillEllipse(&ellipse(cx, cy + 2.0 * s, (26.0 + q * 1.6) * s, (14.0 + q * 1.2) * s), &b); } } }
        }
        let row = |top: f32, bottom: f32| rect(cx - bw / 2.0, cy + top * s, cx + bw / 2.0, cy + bottom * s);
        let w = if hot { SEMI_BOLD } else { NORMAL };
        match &it.kind {
            _ if side.formats => p.text_spaced(&it.label, row(-11.0, 11.0), if hot && !th.classic { 15.5 } else { 13.0 }, col, if th.classic { MEDIUM } else if hot { BOLD } else { SEMI_BOLD }, 0.08), // só o nome, com letras espaçadas
            Item::Icon(g) => {
                p.icon(*g, rect(cx - 20.0 * s, cy - 23.0 * s, cx + 20.0 * s, cy - 3.0 * s), 14.0, col);
                p.text(&it.label, row(0.0, 18.0), 11.0, col, w, CENTER);
            }
            Item::Free => { // o convite para definir o atalho
                p.feather("M12 5v14M5 12h14", rect(cx - 10.0 * s, cy - 28.0 * s, cx + 10.0 * s, cy - 12.0 * s), 14.0 * s, col, 2.0);
                if let (Ok(f), Some(b)) = (p.format(10.0, w, CENTER, None, true), p.brush(col)) {
                    unsafe { p.rt.DrawText(&it.label.encode_utf16().collect::<Vec<_>>(), &f, &row(-8.0, 28.0), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
                }
            }
            Item::Program(exe) => {
                let ip = if hot { 34.0 } else { 30.0 } * s / 2.0;
                if let Some(b) = exe_icon(exe, (48.0 * s) as i32).and_then(|b| unsafe { p.rt.CreateBitmapFromWicBitmap(&b, None) }.ok()) {
                    unsafe { p.rt.DrawBitmap(&b, Some(&rect(cx - ip, cy - ip - 8.0 * s, cx + ip, cy + ip - 8.0 * s)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
                }
                p.text(&it.label, row(10.0, 26.0), 10.5, col, w, CENTER);
            }
        }
    }
}
fn ellipse(x: f32, y: f32, rx: f32, ry: f32) -> D2D1_ELLIPSE { D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: rx, radiusY: ry } }

/// Centro: nome do lado, quantidade de arquivos e pontinhos dos lados.
fn middle(p: &Painter, l: &Look, c: f32, r_in: f32) {
    use vizu_core::i18n::t;
    let (s, th, n, name) = (p.s, p.th, l.sides.len(), &l.sides[l.side].name);
    let ring = |r: f32, col: Color, w: f32| if let Some(b) = p.brush(col) { unsafe { p.rt.DrawEllipse(&ellipse(c, c, r, r), &b, w, None) } };
    let line = |text: &str, top: f32, bottom: f32, size: f32, col: Color, w| p.text(text, rect(c - r_in, c + top * s, c + r_in, c + bottom * s), size, col, w, CENTER);
    let dots = |dw: f32, dl: f32, gap: f32, top: f32, bottom: f32, radius: f32, on: Color, off: Color| {
        let mut x = c - ((n - 1) as f32 * (dw + gap) + dl) * s / 2.0;
        for i in 0..n { let w = if i == l.side { dl } else { dw } * s; p.fill(rect(x, c + top * s, x + w, c + bottom * s), radius * s, if i == l.side { on } else { off }); x += w + gap * s; }
    };
    let count = if l.launch { t("Programas", "Programs", "Programas").to_string() } else { format!("{}{}", l.files, if l.files == 1 { t(" arquivo", " file", " archivo") } else { t(" arquivos", " files", " archivos") }) };
    let lens = r_in - 8.0 * s;
    if th.classic {
        if l.hot == -1 { ring(r_in + 2.0 * s, rgb(0xFF6633), 1.5 * s); }
        line(name, -22.0, -2.0, 15.5, rgb(0xFFFFFF), MEDIUM);
        line(&count, 1.0, 17.0, 12.0, rgb(0xBCC2CC), NORMAL);
        if n > 1 { dots(6.5, 16.0, 4.5, 26.0, 29.5, 1.7, rgb(0xFF6633), rgb(0x5C6472)); }
        return;
    }
    if l.hot == -1 {
        if th.neon { ring(lens, rgba(neon_color(), 0.9), 1.5 * s); ring(lens, rgba(neon_color(), 0.25), 5.0 * s); }
        else { ring(lens, if th.dark { rgba(0xFFFFFF, 0.35) } else { rgba(0, 0.18) }, 1.2 * s); }
    }
    let muted = rgb(if th.dark { 0x8E8E95 } else { 0x7A7A82 });
    line(&count.to_uppercase(), -26.0, -14.0, 8.5, muted, SEMI_BOLD);
    line(name, -14.0, 6.0, 15.0, if th.neon { rgb(neon_color()) } else { rgb(if th.dark { 0xFFFFFF } else { 0x1D1D1F }) }, BOLD);
    if n < 2 { return; }
    let short = |i: usize| { let s = &l.sides[i % n].name; if s.chars().count() > 7 { s.chars().take(6).collect::<String>() + "." } else { s.clone() } };
    line(&format!("\u{2039} {} \u{B7} {} \u{203A}", short(l.side + n - 1), short(l.side + 1)), 6.0, 18.0, 8.5, muted, SEMI_BOLD);
    let on = if th.neon { rgb(neon_color()) } else if windows_theme() { th.accent } else { rgb(if th.dark { 0x9AA1AD } else { 0x1D1D1F }) };
    dots(6.0, 14.0, 4.0, 24.0, 27.0, 1.5, on, if th.dark { rgba(0xFFFFFF, 0.18) } else { rgba(0, 0.14) });
}
