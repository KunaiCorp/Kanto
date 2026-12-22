#![allow(non_snake_case)]
// Bindings de whisper.h et parakeet.h (whisper.cpp v1.9.6, D22) + liaison de whisper.lib ; copie des DLL à côté des exécutables
use std::{env, fs, path::PathBuf};

fn main() {
    let Tools = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../.tools");
    let Src = Tools.join("whisper.cpp");
    let Build = env::var("KANTO_WHISPER_BUILD").map(PathBuf::from).unwrap_or_else(|_| Tools.join("build-dl"));

    // sans .tools/libclang, bindgen cherche un LLVM installé
    let LibClang = Tools.join("libclang/clang/native");
    if env::var("LIBCLANG_PATH").is_err() && LibClang.exists() {
        unsafe { env::set_var("LIBCLANG_PATH", LibClang) };
    }
    let Bindings = bindgen::Builder::default()
        .header(Src.join("include/whisper.h").to_string_lossy())
        .header(Src.join("include/parakeet.h").to_string_lossy())
        // whisper.h inclut déjà ggml-backend.h (via ggml-cpu.h) : ne pas l'ajouter une 2e fois
        .clang_arg(format!("-I{}", Src.join("ggml/include").display()))
        .allowlist_function("whisper_.*")
        // énumération des périphériques de calcul (mini-bench CPU / GPU, D18)
        .allowlist_function("ggml_backend_dev_(count|get|name|description|type)")
        // build de distribution (GGML_BACKEND_DL) : backends CPU / Vulkan chargés à la demande
        .allowlist_function("ggml_backend_load_all_from_path")
        .allowlist_type("whisper_.*")
        .allowlist_function("parakeet_.*")
        .allowlist_type("parakeet_.*")
        .layout_tests(false)
        .generate()
        .expect("bindgen whisper.h");
    let Out = PathBuf::from(env::var("OUT_DIR").unwrap());
    Bindings.write_to_file(Out.join("bindings.rs")).unwrap();

    println!("cargo:rustc-link-search=native={}", Build.join("src/Release").display());
    println!("cargo:rustc-link-lib=dylib=whisper");
    println!("cargo:rustc-link-lib=dylib=parakeet");
    println!("cargo:rustc-link-search=native={}", Build.join("ggml/src/Release").display());
    println!("cargo:rustc-link-lib=dylib=ggml");
    println!("cargo:rustc-link-lib=dylib=ggml-base");

    // OUT_DIR = target/<profil>/build/<crate>/out → target/<profil> (+ deps pour les tests)
    let Target = Out.ancestors().nth(3).unwrap().to_path_buf();
    for Dir in [Target.clone(), Target.join("deps")] {
        let _ = fs::create_dir_all(&Dir);
        for Dll in fs::read_dir(Build.join("bin/Release")).unwrap().flatten() {
            let P = Dll.path();
            if P.extension().map(|e| e == "dll").unwrap_or(false) {
                let _ = fs::copy(&P, Dir.join(P.file_name().unwrap()));
            }
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=KANTO_WHISPER_BUILD");
}
