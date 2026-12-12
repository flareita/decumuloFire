fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint build failed");

    // Windows: link the compiled resource (icon + version info) prepared by release.sh.
    println!("cargo:rerun-if-env-changed=DECUMULOFIRE_WIN_RES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if let Ok(res) = std::env::var("DECUMULOFIRE_WIN_RES") {
            println!("cargo:rerun-if-changed={res}");
            println!("cargo:rustc-link-arg-bins={res}");
        }
    }
}
