// Génère les bindings de whisper.h (v1.9.6) et lie whisper.lib ; copie les DLL à côté de l'exécutable
#![allow(non_snake_case)]
use std::{env, fs, path::PathBuf};

fn main() {
    let Tools = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../.tools");
    let Src = Tools.join("whisper.cpp");
    let Build = Tools.join("build-vk");

    if env::var("LIBCLANG_PATH").is_err() {
        // libclang installé par pip dans .tools/libclang (pas de LLVM sur le poste)
        unsafe { env::set_var("LIBCLANG_PATH", Tools.join("libclang/clang/native")) };
    }
    let Bindings = bindgen::Builder::default()
        .header(Src.join("include/whisper.h").to_string_lossy())
        .clang_arg(format!("-I{}", Src.join("ggml/include").display()))
        .allowlist_function("whisper_.*")
        .allowlist_type("whisper_.*")
        .layout_tests(false)
        .generate()
        .expect("bindgen whisper.h");
    let Out = PathBuf::from(env::var("OUT_DIR").unwrap());
    Bindings.write_to_file(Out.join("bindings.rs")).unwrap();

    println!("cargo:rustc-link-search=native={}", Build.join("src/Release").display());
    println!("cargo:rustc-link-lib=dylib=whisper");

    // OUT_DIR = target/<profil>/build/pipeline-xxx/out → target/<profil>
    let Target = Out.ancestors().nth(3).unwrap().to_path_buf();
    for Dll in fs::read_dir(Build.join("bin/Release")).unwrap().flatten() {
        let P = Dll.path();
        if P.extension().map(|e| e == "dll").unwrap_or(false) {
            let _ = fs::copy(&P, Target.join(P.file_name().unwrap()));
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
