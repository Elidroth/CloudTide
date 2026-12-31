//! Icon and version for the exe.
fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    // The Tauri CLI, which makes the installer, hands over its --config here; betas set their version that way.
    println!("cargo:rerun-if-env-changed=TAURI_CONFIG");
    let version = std::env::var("TAURI_CONFIG")
        .ok()
        .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok()?["version"].as_str().map(str::to_string))
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap());
    println!("cargo:rustc-env=CLOUDTIDE_VERSION={version}");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    tauri_winres::WindowsResource::new()
        .set_icon("icons/icon.ico")
        .set("ProductName", "CloudTide")
        .set("FileDescription", "CloudTide")
        .set("ProductVersion", &version)
        .set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
</assembly>"#,
        )
        .compile()
        .expect("exe resources");
}
