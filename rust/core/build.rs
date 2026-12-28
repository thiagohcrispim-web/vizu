// Versão única (Vizu.rc), bibliotecas nativas e, para os testes, as fontes embutidas como no Vizu.exe.
use std::{env, fs, path::{Path, PathBuf}, process::Command};

fn roda(c: &mut Command) {
    let st = c.status().unwrap_or_else(|e| panic!("{c:?}: {e}"));
    assert!(st.success(), "{c:?} falhou");
}

fn main() {
    let raiz = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..").canonicalize().unwrap();
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());

    let rc = fs::read_to_string(raiz.join("Vizu.rc")).expect("Vizu.rc");
    let versao = rc.split("VALUE \"FileVersion\", \"").nth(1).and_then(|s| s.split('"').next()).expect("FileVersion no Vizu.rc");
    println!("cargo:rustc-env=VIZU_VERSAO={versao}");
    println!("cargo:rerun-if-changed={}", raiz.join("Vizu.rc").display());

    // libwebp e libcdr: feitas pelo nativas.sh. O shim da libcdr é compilado aqui.
    let build = raiz.join("build");
    for l in ["webp/libwebp.a", "cdr/libvizucdr.a"].map(|n| build.join("rust-nativas").join(n)) {
        assert!(l.exists(), "falta {}: rode rust/nativas.sh (o rust/build.sh faz isso)", l.display());
        println!("cargo:rerun-if-changed={}", l.display());
        println!("cargo:rustc-link-search=native={}", l.parent().unwrap().display());
    }
    println!("cargo:rerun-if-changed=native/cdr_shim.cc");
    let src = build.join("cdr-src");
    let o = out.join("cdr_shim.o");
    roda(Command::new("x86_64-w64-mingw32-g++").args(["-std=c++17", "-O2", "-Wall", "-c", "native/cdr_shim.cc", "-o"]).arg(&o)
        .arg("-I").arg(src.join("libcdr-0.1.9/inc")).arg("-I").arg(src.join("librevenge-0.0.6/inc")));
    let a = out.join("libvizucdrshim.a");
    let _ = fs::remove_file(&a);
    roda(Command::new("x86_64-w64-mingw32-ar").arg("rcs").arg(&a).arg(&o));
    println!("cargo:rustc-link-search=native={}", out.display());
    // A ordem importa para o ld do MinGW (quem usa vem antes).
    for l in ["vizucdrshim", "vizucdr", "webp"] { println!("cargo:rustc-link-lib=static:-bundle={l}"); }
    for l in ["stdc++", "winpthread"] { println!("cargo:rustc-link-lib=static:-bundle={l}"); }
    let libs = Command::new("x86_64-w64-mingw32-g++").arg("-print-file-name=libstdc++.a").output().unwrap();
    let stdcpp = PathBuf::from(String::from_utf8(libs.stdout).unwrap().trim());
    println!("cargo:rustc-link-search=native={}", stdcpp.parent().unwrap().display());

    // Só os testes desta crate levam este recurso (rustc-link-arg não passa para quem depende dela).
    let mut t = String::new();
    for (id, f) in [(40, "Inter-400.otf"), (41, "Inter-500.otf"), (42, "Inter-600.otf"), (43, "Inter-700.otf"), (44, "SpaceGrotesk-500.ttf"), (45, "SpaceGrotesk-700.ttf")] {
        t += &format!("{id} RCDATA \"{}\"\n", raiz.join("fonts").join(f).display());
    }
    // Modelo do PPTX e motor de PDF, com os números do Vizu.rc.
    for (id, f) in [(320, "pptx/slideMaster1.xml"), (321, "pptx/slideLayout1.xml"), (322, "pptx/theme1.xml"), (323, "pptx/defaultTextStyle.xml"), (330, "build/pdfium.dll.gz")] {
        if raiz.join(f).exists() { t += &format!("{id} RCDATA \"{}\"\n", raiz.join(f).display()); }
        println!("cargo:rerun-if-changed={}", raiz.join(f).display());
    }
    fs::write(out.join("fontes.rc"), t).unwrap();
    let res = out.join("fontes.res.o");
    roda(Command::new("x86_64-w64-mingw32-windres").arg(out.join("fontes.rc")).args(["-O", "coff", "-o"]).arg(&res));
    println!("cargo:rustc-link-arg={}", res.display());
}
