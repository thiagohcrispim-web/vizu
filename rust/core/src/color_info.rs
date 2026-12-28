//! Conta-gotas: CMYK (perfil de impressão do Windows) e PANTONE mais próximo (CIEDE2000). Tudo consultivo.
use crate::{error::Res, pantone::COATED, text::{hp, path_from_wide}};
use std::sync::{Mutex, OnceLock};
use windows::{core::PWSTR, Win32::{Storage::FileSystem::{FILE_SHARE_READ, OPEN_EXISTING}, UI::ColorSystem::*}};

/// `pantone` vazio = sem equivalente próximo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Info { pub cmyk: String, pub pantone: String }

/// sRGB -> RSWOP.icm (vem com o Windows) pela gestão de cores do sistema. 0 = sem o perfil.
fn transform() -> isize {
    static T: OnceLock<isize> = OnceLock::new();
    *T.get_or_init(|| unsafe {
        let mut b = [0u16; 260];
        let mut n = size_of_val(&b) as u32;
        if !GetColorDirectoryW(None, Some(PWSTR(b.as_mut_ptr())), &mut n).as_bool() { return 0; }
        let dir = path_from_wide(&b);
        let h = ["sRGB Color Space Profile.icm", "RSWOP.icm"].map(|f| {
            let p = hp(&dir.join(f));
            OpenColorProfileW(&PROFILE { dwType: PROFILE_FILENAME, pProfileData: p.as_ptr() as _, cbDataSize: (p.len() as u32 + 1) * 2 }, PROFILE_READ, FILE_SHARE_READ.0, OPEN_EXISTING.0)
        });
        let r = if h[0] != 0 && h[1] != 0 { CreateMultiProfileTransform(&h, &[INTENT_RELATIVE_COLORIMETRIC; 2], BEST_MODE, INDEX_DONT_CARE) } else { 0 };
        for p in h { if p != 0 { let _ = CloseColorProfile(Some(p)); } }
        r
    })
}
fn channels(rgb: u32) -> [u32; 3] { [rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255] }
/// Porcentagens de 0 a 100. Sem o perfil, cai na fórmula simples.
fn cmyk(rgb: u32) -> [i32; 4] {
    let c = channels(rgb);
    let t = transform();
    if t != 0 {
        let [red, green, blue] = c.map(|v| v as u16 * 257);
        let (input, mut out) = (COLOR { rgb: RGBCOLOR { red, green, blue } }, COLOR::default());
        unsafe {
            if TranslateColors(t, &input, 1, COLOR_RGB, &mut out, COLOR_CMYK).as_bool() {
                let v = out.cmyk;
                return [v.cyan, v.magenta, v.yellow, v.black].map(|v| (v as f64 * 100.0 / 65535.0).round() as i32);
            }
        }
    }
    simple_cmyk(c)
}
fn simple_cmyk(c: [u32; 3]) -> [i32; 4] {
    let c = c.map(|v| v as f64 / 255.0);
    let k = 1.0 - c[0].max(c[1]).max(c[2]);
    if k >= 1.0 { return [0, 0, 0, 100]; }
    let p = |v: f64| ((1.0 - v - k) / (1.0 - k) * 100.0).round() as i32;
    [p(c[0]), p(c[1]), p(c[2]), (k * 100.0).round() as i32]
}

#[derive(Clone, Copy)]
struct Lab { l: f64, a: f64, b: f64 }
fn to_lab(rgb: u32) -> Lab { // D65
    let [r, g, b] = channels(rgb).map(|v| { let v = v as f64 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (x, y, z) = (f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047), f(0.2126 * r + 0.7152 * g + 0.0722 * b), f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883));
    Lab { l: 116.0 * y - 16.0, a: 500.0 * (x - y), b: 200.0 * (y - z) }
}
fn delta_e2000(p: Lab, q: Lab) -> f64 {
    let seven = |c: f64| { let c = c.powi(7); (c / (c + 6103515625.0)).sqrt() };
    let g = 0.5 * (1.0 - seven((p.a.hypot(p.b) + q.a.hypot(q.b)) / 2.0));
    let (a1, a2) = ((1.0 + g) * p.a, (1.0 + g) * q.a);
    let (c1, c2) = (a1.hypot(p.b), a2.hypot(q.b));
    let hue = |b: f64, a: f64| if a == 0.0 && b == 0.0 { 0.0 } else { let h = b.atan2(a).to_degrees(); if h < 0.0 { h + 360.0 } else { h } };
    let (h1, h2) = (hue(p.b, a1), hue(q.b, a2));
    let (mut dh, mut hm) = (0.0, h1 + h2);
    if c1 * c2 != 0.0 {
        dh = h2 - h1;
        if dh > 180.0 { dh -= 360.0; } else if dh < -180.0 { dh += 360.0; }
        if (h1 - h2).abs() > 180.0 { hm += if hm < 360.0 { 360.0 } else { -360.0 }; }
        hm /= 2.0;
    }
    let cos = |d: f64| d.to_radians().cos();
    let (lm, cm) = ((p.l + q.l) / 2.0, (c1 + c2) / 2.0);
    let t = 1.0 - 0.17 * cos(hm - 30.0) + 0.24 * cos(2.0 * hm) + 0.32 * cos(3.0 * hm + 6.0) - 0.2 * cos(4.0 * hm - 63.0);
    let turn = 30.0 * (-((hm - 275.0) / 25.0).powi(2)).exp();
    let l50 = (lm - 50.0).powi(2);
    let l = (q.l - p.l) / (1.0 + 0.015 * l50 / (20.0 + l50).sqrt());
    let c = (c2 - c1) / (1.0 + 0.045 * cm);
    let h = 2.0 * (c1 * c2).sqrt() * (dh / 2.0).to_radians().sin() / (1.0 + 0.015 * cm * t);
    (l * l + c * c + h * h - (2.0 * turn).to_radians().sin() * 2.0 * seven(cm) * c * h).sqrt()
}
/// PANTONE Coated mais próximo; vazio se nada estiver razoavelmente perto (ΔE > 10).
fn nearest_pantone(rgb: u32) -> &'static str {
    static LABS: OnceLock<Vec<Lab>> = OnceLock::new();
    let labs = LABS.get_or_init(|| COATED.iter().map(|c| to_lab(c.1)).collect());
    let me = to_lab(rgb);
    let (mut best, mut name) = (1e9, "");
    for (q, c) in labs.iter().zip(COATED) {
        if (q.l - me.l).abs() > best * 2.5 { continue; } // S_L <= 1,75, então ΔE2000 >= |ΔL|/1,75: poda segura
        let d = delta_e2000(me, *q);
        if d < best { (best, name) = (d, c.0); }
    }
    if best > 10.0 { "" } else { name }
}

/// Cor 0xRRGGBB (o C++ usa COLORREF, que é ao contrário). Guarda a última: o desenho chama a cada movimento do mouse.
pub fn of(rgb: u32) -> Res<Info> {
    static LAST: Mutex<Option<(u32, Info)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((c, i)) = &*last { if *c == rgb { return Ok(i.clone()); } }
    let [c, m, y, k] = cmyk(rgb);
    let i = Info { cmyk: format!("CMYK {c} · {m} · {y} · {k}"), pantone: nearest_pantone(rgb).into() };
    *last = Some((rgb, i.clone()));
    Ok(i)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ciede2000() { // pares de referência de Sharma, Wu e Dalal
        for (p, q, want) in [
            ((50.0, 2.6772, -79.7751), (50.0, 0.0, -82.7485), 2.0425), ((50.0, 0.0, 0.0), (50.0, -1.0, 2.0), 2.3669), ((50.0, 2.49, -0.001), (50.0, -2.49, 0.0011), 7.2195),
            ((50.0, 2.5, 0.0), (61.0, -5.0, 29.0), 22.8977), ((60.2574, -34.0099, 36.2677), (60.4626, -34.1751, 39.4387), 1.2644), ((2.0776, 0.0795, -1.135), (0.9033, -0.0636, -0.5514), 0.9082),
        ] {
            let l = |(l, a, b)| Lab { l, a, b };
            assert!((delta_e2000(l(p), l(q)) - want).abs() < 1e-4, "{p:?} {q:?}");
        }
    }
    #[test]
    fn cores() {
        assert_eq!(COATED.len(), 1831);
        assert_eq!([0xF6EB61, 0xC0AEE7].map(nearest_pantone), ["100 C", "942 C"]);
        assert_eq!([[0, 0, 0], [255, 0, 0], [128, 64, 32]].map(simple_cmyk), [[0, 0, 0, 100], [0, 100, 100, 0], [0, 50, 75, 50]]);
        let i = of(0xFFC72C).unwrap();
        assert_eq!(i.pantone, "123 C");
        assert!(i.cmyk.starts_with("CMYK ") && i.cmyk.split(" · ").count() == 4);
        assert_eq!(of(0xFFC72C).unwrap(), i);
    }
}
