//! vizu-trace: raster image -> SVG.
//! Usage: vizu-trace <input> <output.svg> [--mode auto|logo|illustration|photo|bw]
//! Exit 0 on success; on failure prints one line to stderr and exits 1.
use std::{env, fs, process::ExitCode, time::Instant};
use vtracer::{ColorImage, ColorMode, Config, Hierarchical};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode { Logo, Illustration, Photo, Bw }

fn parse_mode(s: &str) -> Option<Option<Mode>> {
    Some(match s {
        "auto" => None,
        "logo" => Some(Mode::Logo),
        "illustration" => Some(Mode::Illustration),
        "photo" => Some(Mode::Photo),
        "bw" => Some(Mode::Bw),
        _ => return None,
    })
}

/// Picks a mode from the image: few distinct colours = logo, grey only = bw.
fn detect(rgba: &[u8]) -> Mode {
    let mut seen = std::collections::HashSet::new();
    let mut grey = true;
    for p in rgba.chunks_exact(4).step_by(7) {
        if p[3] < 128 { continue; }
        let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
        if (r - g).abs() > 24 || (g - b).abs() > 24 { grey = false; }
        seen.insert((p[0] >> 3, p[1] >> 3, p[2] >> 3));
    }
    let n = seen.len();
    if grey && n <= 4 { Mode::Bw } else if n <= 64 { Mode::Logo } else if n <= 1500 { Mode::Illustration } else { Mode::Photo }
}

fn config(mode: Mode) -> Config {
    let mut c = Config::default();
    match mode {
        Mode::Bw => { c.color_mode = ColorMode::Binary; c.filter_speckle = 4; }
        Mode::Logo => { c.color_precision = 6; c.layer_difference = 32; c.filter_speckle = 8; c.corner_threshold = 60; }
        Mode::Illustration => { c.color_precision = 7; c.layer_difference = 16; c.filter_speckle = 4; }
        Mode::Photo => { c.color_precision = 8; c.layer_difference = 8; c.filter_speckle = 10; c.corner_threshold = 180; }
    }
    c.hierarchical = Hierarchical::Stacked;
    c
}

fn trace(rgba: Vec<u8>, w: usize, h: usize, mode: Option<Mode>) -> Result<(String, Mode), String> {
    let mode = mode.unwrap_or_else(|| detect(&rgba));
    let img = ColorImage { pixels: rgba, width: w, height: h };
    let svg = vtracer::convert(img, config(mode))?;
    Ok((svg.to_string(), mode))
}

fn run() -> Result<(), String> {
    let a: Vec<String> = env::args().collect();
    if a.len() < 3 { return Err("usage: vizu-trace <input> <output.svg> [--mode auto|logo|illustration|photo|bw]".into()); }
    let mut mode = None;
    let mut i = 3;
    while i < a.len() {
        match a[i].as_str() {
            "--mode" if i + 1 < a.len() => { mode = parse_mode(&a[i + 1]).ok_or("invalid --mode")?; i += 2; }
            x => return Err(format!("unknown argument: {x}")),
        }
    }
    let t = Instant::now();
    let img = image::open(&a[1]).map_err(|e| format!("cannot read image: {e}"))?.to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 { return Err("empty image".into()); }
    let (svg, used) = trace(img.into_raw(), w, h, mode)?;
    let tmp = format!("{}.part", a[2]);
    fs::write(&tmp, svg).map_err(|e| format!("cannot write svg: {e}"))?;
    fs::rename(&tmp, &a[2]).map_err(|e| format!("cannot write svg: {e}"))?;
    eprintln!("ok mode={used:?} {w}x{h} {}ms", t.elapsed().as_millis());
    Ok(())
}

fn main() -> ExitCode {
    match run() { Ok(()) => ExitCode::SUCCESS, Err(e) => { eprintln!("error: {e}"); ExitCode::FAILURE } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn img(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        let f = &f; (0..h).flat_map(|y| (0..w).flat_map(move |x| f(x, y))).collect()
    }
    #[test]
    fn red_circle_on_white_is_logo_and_has_path() {
        let px = img(64, 64, |x, y| {
            let (dx, dy) = (x as i32 - 32, y as i32 - 32);
            if dx * dx + dy * dy < 400 { [220, 20, 20, 255] } else { [255, 255, 255, 255] }
        });
        let (svg, mode) = trace(px, 64, 64, None).unwrap();
        assert_eq!(mode, Mode::Logo);
        assert!(svg.starts_with("<?xml") && svg.contains("<svg") && svg.contains("<path"));
        assert!(svg.contains("#DC1414") || svg.to_lowercase().contains("#dc1414"), "{svg}");
    }
    #[test]
    fn black_square_is_bw() {
        let px = img(32, 32, |x, y| if (8..24).contains(&x) && (8..24).contains(&y) { [0, 0, 0, 255] } else { [255; 4] });
        let (svg, mode) = trace(px, 32, 32, None).unwrap();
        assert_eq!(mode, Mode::Bw);
        assert!(svg.contains("<path"));
    }
    #[test]
    fn modes_parse() {
        assert_eq!(parse_mode("photo"), Some(Some(Mode::Photo)));
        assert_eq!(parse_mode("x"), None);
    }
}
