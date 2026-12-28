// Recursos do Vizu.exe: o Vizu.rc de verdade, com caminhos absolutos e a DLL em Rust no lugar da DLL do C++.
// Quem quiser o Vizu.exe completo roda o rust/build.sh, que faz a DLL antes. Sem ela (cargo test), o recurso 2 fica de fora.
use std::{env, fs, path::{Path, PathBuf}, process::Command};

fn main() {
    let raiz = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..").canonicalize().unwrap();
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let dll = env::var("VIZU_DLL").ok(); // caminho da DesignThumbs.dll em Rust, dado pelo build.sh
    println!("cargo:rerun-if-env-changed=VIZU_DLL");
    let rc = raiz.join("Vizu.rc");
    println!("cargo:rerun-if-changed={}", rc.display());
    let mut novo = String::new();
    for l in fs::read_to_string(&rc).expect("Vizu.rc").lines() {
        let recurso = l.starts_with(|c: char| c.is_ascii_digit());
        let (Some(a), Some(b)) = (l.find('"'), l.rfind('"')) else { novo += l; novo += "\n"; continue };
        if !recurso { novo += l; novo += "\n"; continue; }
        let nome = &l[a + 1..b];
        let arq = match &dll { _ if nome != "DesignThumbs.dll" => raiz.join(nome), Some(d) => PathBuf::from(d), None => continue };
        println!("cargo:rerun-if-changed={}", arq.display());
        if !arq.exists() { // só acontece com build/pdfium.dll.gz, que não fica no git
            assert!(dll.is_none(), "falta {}: rode ./build.sh uma vez, ele baixa e confere o pdfium", arq.display());
            println!("cargo:warning=falta {}: este Vizu.exe fica sem esse recurso", arq.display());
            continue;
        }
        novo += &format!("{}\"{}\"\n", &l[..a], arq.display());
    }
    fs::write(out.join("vizu.rc"), novo).unwrap();
    let res = out.join("vizu.res.o");
    let st = Command::new("x86_64-w64-mingw32-windres").arg(out.join("vizu.rc")).args(["-O", "coff", "-o"]).arg(&res).status().expect("windres");
    assert!(st.success(), "windres falhou");
    println!("cargo:rustc-link-arg-bins={}", res.display());
}
