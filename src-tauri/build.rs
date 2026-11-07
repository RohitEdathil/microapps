fn main() {
    // Pick up new or changed files under `resources/` during `tauri dev`.
    println!("cargo:rerun-if-changed=resources");
    tauri_build::build()
}
