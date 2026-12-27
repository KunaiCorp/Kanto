fn main() {
    // without this line, changing the icon does not update the exe resources
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
