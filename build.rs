// Ikona i opis programu, które widać w Windowsie. GPUI bierze ikonę okna z zasobu numer 1.
use std::{env, fs, path::Path};

fn main() {
    let version = env!("CARGO_PKG_VERSION");
    let (numbers, shown) = (version.replace('.', ","), version.strip_suffix(".0").unwrap_or(version));
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icon.ico").display().to_string().replace('\\', "/");
    println!("cargo:rerun-if-changed={icon}");
    let rc = Path::new(&env::var("OUT_DIR").unwrap()).join("app.rc");
    fs::write(&rc, format!(r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
{{
  BLOCK "StringFileInfo" {{
    BLOCK "040904b0" {{
      VALUE "FileDescription", "Tarkov Compass"
      VALUE "ProductName", "Tarkov Compass"
      VALUE "FileVersion", "{shown}"
      VALUE "ProductVersion", "{shown}"
    }}
  }}
  BLOCK "VarFileInfo" {{ VALUE "Translation", 0x409, 1200 }}
}}
"#)).unwrap();
    embed_resource::compile(rc, embed_resource::NONE).manifest_required().unwrap();
}
