fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/login.m");
        println!("cargo:rustc-link-lib=framework=ServiceManagement");
        cc::Build::new()
            .file("src/login.m")
            .flag("-fobjc-arc")
            .compile("bridge_login");
    }
    #[cfg(target_os = "linux")]
    {
        let lib = pkg_config::probe_library("libsecret-1").expect("Install libsecret-1-dev");
        cc::Build::new()
            .includes(lib.include_paths)
            .file("src/secret.c")
            .compile("bridge_secret");
        println!("cargo:rerun-if-changed=src/secret.c");
    }
    tauri_build::build();
}
