#[path = "assets/icon.rs"]
mod icon;

const BRAND: &str = "LineSum";
const LOCAL_NAME: &str = "行算";

fn main() {
    println!("cargo:rustc-env=APP_BRAND={BRAND}");
    println!("cargo:rustc-env=APP_ZH={LOCAL_NAME}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.rs");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    icon::generate(&out, BRAND);
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let rc = out.join(format!("{BRAND}.rc"));
        let path = out.to_string_lossy().replace('\\', "/");
        let version = env!("CARGO_PKG_VERSION");
        let parts = version.split(['-', '+']).next().unwrap().replace('.', ",");
        std::fs::write(
            &rc,
            format!(
                r#"#pragma code_page(65001)
1 ICON "{path}/{BRAND}.ico"
2 ICON "{path}/{BRAND}-document.ico"
1 VERSIONINFO
 FILEVERSION {parts},0
 PRODUCTVERSION {parts},0
 FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "FileDescription", "{LOCAL_NAME} · {BRAND} 即时计算器"
   VALUE "ProductName", "{BRAND}"
   VALUE "OriginalFilename", "{BRAND}.exe"
   VALUE "CompanyName", "zixuan203344"
   VALUE "FileVersion", "{version}"
   VALUE "ProductVersion", "{version}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#
            ),
        )
        .unwrap();
        embed_resource::compile_for(rc, [BRAND], embed_resource::NONE)
            .manifest_required()
            .expect("compile application and document icons");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // The named window-subclass exports require Common Controls 6.
        // Include the dependency in both the application and UI test executables.
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
