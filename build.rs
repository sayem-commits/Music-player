#[cfg(target_os = "windows")]
fn main() {
    println!("cargo:rerun-if-changed=assets/aurora-music.ico");

    let mut resources = winres::WindowsResource::new();
    resources.set_icon("assets/aurora-music.ico");
    resources
        .compile()
        .expect("failed to embed the Aurora Music Windows icon");
}

#[cfg(not(target_os = "windows"))]
fn main() {}
