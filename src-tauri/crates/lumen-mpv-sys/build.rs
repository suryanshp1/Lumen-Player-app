use std::path::Path;

fn main() {
    println!("cargo:rerun-if-env-changed=LIBMPV_DIR");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");

    if let Ok(custom_dir) = std::env::var("LIBMPV_DIR") {
        let lib_dir = Path::new(&custom_dir).join("lib");
        if lib_dir.exists() {
            println!("cargo:rustc-link-search=native={}", lib_dir.display());
            println!("cargo:rustc-link-lib=dylib=mpv");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());
            return;
        }
    }

    if pkg_config::Config::new()
        .atleast_version("2.0")
        .probe("mpv")
        .is_ok()
    {
        for candidate in ["/opt/homebrew/opt/mpv/lib", "/usr/local/opt/mpv/lib"] {
            if Path::new(candidate).exists() {
                println!("cargo:rustc-link-arg=-Wl,-rpath,{candidate}");
            }
        }
        return;
    }

    // Fallback for Homebrew without pkg-config configured in PATH
    for candidate in ["/opt/homebrew/opt/mpv/lib", "/usr/local/opt/mpv/lib"] {
        let p = Path::new(candidate);
        if p.join("libmpv.dylib").exists() || p.join("libmpv.2.dylib").exists() {
            println!("cargo:rustc-link-search=native={}", p.display());
            println!("cargo:rustc-link-lib=dylib=mpv");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", p.display());
            return;
        }
    }

    panic!(
        "libmpv not found. Install via `brew install mpv pkgconf` or set LIBMPV_DIR to a built prefix."
    );
}
