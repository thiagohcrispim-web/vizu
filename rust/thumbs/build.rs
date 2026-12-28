// Versão e nome do arquivo (DesignThumbs.rc, sem mudança nenhuma).
use std::{env, path::{Path, PathBuf}, process::Command};

fn main() {
    let rc = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../DesignThumbs.rc").canonicalize().unwrap();
    let res = PathBuf::from(env::var("OUT_DIR").unwrap()).join("thumbs.res.o");
    let st = Command::new("x86_64-w64-mingw32-windres").arg(&rc).args(["-O", "coff", "-o"]).arg(&res).status().expect("windres");
    assert!(st.success(), "windres falhou");
    println!("cargo:rerun-if-changed={}", rc.display());
    println!("cargo:rustc-link-arg-cdylib={}", res.display());
}
