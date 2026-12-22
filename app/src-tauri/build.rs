fn main() {
    // sans cette ligne, changer l'icône ne met pas à jour les ressources de l'exe
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
