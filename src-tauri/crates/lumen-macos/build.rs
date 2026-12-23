fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/lumen_macos_shim.m");
        cc::Build::new()
            .file("src/lumen_macos_shim.m")
            .flag("-fobjc-arc")
            .flag("-fmodules")
            .flag("-mmacosx-version-min=14.0")
            .compile("lumen_macos_shim");

        for fw in [
            "AppKit",
            "Foundation",
            "QuartzCore",
            "CoreAudio",
            "AudioToolbox",
            "VideoToolbox",
            "CoreVideo",
            "CoreMedia",
            "Vision",
            "CoreGraphics",
            "Security",
            "OpenGL",
            "IOKit",
            "MediaPlayer",
        ] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
}
