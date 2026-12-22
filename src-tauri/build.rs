fn main() {
    // The Windows resource compiler embeds the ICO separately from the dashboard assets.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    tauri_build::build()
}
