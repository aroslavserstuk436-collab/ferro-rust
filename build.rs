use std::{env, fs, path::PathBuf};

fn main() {
    for file in ["ui", "app.ico", "app.manifest"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let read = |name: &str| fs::read_to_string(format!("ui/{name}")).expect("Missing UI asset");
    let mut js = "'use strict';\n".to_owned();
    for file in [
        "icons", "locale", "notices", "fallback", "fluid", "app", "panels", "events",
    ] {
        js.push_str(&read(&format!("{file}.js")));
        js.push_str("\n;\n");
    }
    if cfg!(feature = "qa") {
        js += &read("test.js");
        js += "\n;\n";
        js += &read("qa.js");
    }
    let html = read("main.html")
        .replace("@@lines", &read("field.svg"))
        .replace("@@mark", &read("mark.svg"))
        .replace("@@css", &(read("style.css") + "\n" + &read("panels.css")))
        .replace("@@js", &js);
    assert!(html.encode_utf16().count() < 1024 * 1024);
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("app.html"),
        html,
    )
    .unwrap();
    winresource::WindowsResource::new()
        .set_icon("app.ico")
        .set_manifest_file("app.manifest")
        .set("ProductName", "FERRO")
        .set("FileDescription", "FERRO • File converter")
        .set("OriginalFilename", "FERRO-Rust.exe")
        .compile()
        .expect("Windows SDK resources");
}
