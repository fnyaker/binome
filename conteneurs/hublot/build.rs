//! Compile le petit pont vers x264 et lie la bibliothèque du système.

fn main() {
    println!("cargo:rerun-if-changed=src/x264.c");
    let x264 = pkg_config::probe_library("x264").expect("libx264-dev manque");
    cc::Build::new()
        .file("src/x264.c")
        .includes(x264.include_paths)
        .warnings_into_errors(true)
        .compile("hublot_x264");
    // Le pont se lie avant la bibliothèque dont il se sert.
    println!("cargo:rustc-link-lib=x264");
}
