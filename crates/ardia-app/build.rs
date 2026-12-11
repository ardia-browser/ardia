use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn swift_sources(dir: &Path) -> Vec<PathBuf> {
    let mut sources: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "swift"))
                .collect()
        })
        .unwrap_or_default();
    sources.sort();
    sources
}

fn write_old_specs() {
    println!("cargo:rerun-if-changed=src/control_ops/old_catalog.json");
    let (Ok(manifest), Ok(out_dir)) = (env::var("CARGO_MANIFEST_DIR"), env::var("OUT_DIR")) else {
        panic!("cargo sets CARGO_MANIFEST_DIR and OUT_DIR for build scripts");
    };
    let catalog = Path::new(&manifest).join("src/control_ops/old_catalog.json");
    let text = std::fs::read_to_string(&catalog)
        .unwrap_or_else(|error| panic!("{}: {error}", catalog.display()));
    let rows: Vec<serde_json::Value> = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{}: {error}", catalog.display()));
    let mut specs = String::from("pub const OLD_SPECS: &[OldSpec] = &[\n");
    for row in &rows {
        let field = |key: &str| {
            row[key]
                .as_str()
                .unwrap_or_else(|| panic!("{}: a method without a string {key}", catalog.display()))
                .to_owned()
        };
        let mutates = row["mutates"]
            .as_bool()
            .unwrap_or_else(|| panic!("{}: a method without a boolean mutates", catalog.display()));
        specs.push_str(&format!(
            "    OldSpec {{ name: {:?}, mutates: {mutates}, description: {:?}, result: {:?} }},\n",
            field("name"),
            field("description"),
            field("result"),
        ));
    }
    specs.push_str("];\n");
    let out = Path::new(&out_dir).join("old_specs.rs");
    std::fs::write(&out, specs).unwrap_or_else(|error| panic!("{}: {error}", out.display()));
}

fn main() {
    write_old_specs();
    println!("cargo:rustc-check-cfg=cfg(translate_shim)");
    println!("cargo:rerun-if-changed=swift/translate");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=ARDIA_LINK_CHROMIUM_FRAMEWORK");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    if let Ok(framework) = env::var("ARDIA_LINK_CHROMIUM_FRAMEWORK")
        && !framework.is_empty()
        && Path::new(&framework).is_file()
    {
        println!("cargo:rustc-link-arg-bin=ardia=-Wl,-weak_library,{framework}");
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => return,
    };
    let (Ok(manifest), Ok(out_dir)) = (env::var("CARGO_MANIFEST_DIR"), env::var("OUT_DIR")) else {
        return;
    };
    let sources = swift_sources(&Path::new(&manifest).join("swift/translate"));
    if sources.is_empty() {
        return;
    }
    let library = Path::new(&out_dir).join("libardia_translate.a");
    let target = format!("{arch}-apple-macos12.0");
    let built = Command::new("xcrun")
        .args([
            "swiftc",
            "-parse-as-library",
            "-emit-library",
            "-static",
            "-module-name",
            "ArdiaTranslate",
            "-target",
            &target,
            "-O",
            "-swift-version",
            "5",
            "-o",
        ])
        .arg(&library)
        .args(&sources)
        .status()
        .is_ok_and(|status| status.success());
    if !built {
        println!(
            "cargo:warning=swiftc couldn't build the translation shim, so page translation is off"
        );
        return;
    }
    println!("cargo:rustc-link-search=native={out_dir}");
    println!("cargo:rustc-link-lib=static=ardia_translate");
    if let Some(sdk) = output("xcrun", &["--sdk", "macosx", "--show-sdk-path"]) {
        println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    }
    if let Some(swiftc) = output("xcrun", &["--find", "swiftc"])
        && let Some(toolchain) = Path::new(&swiftc).parent().and_then(Path::parent)
    {
        println!(
            "cargo:rustc-link-search=native={}",
            toolchain.join("lib/swift/macosx").display()
        );
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-arg=-Wl,-weak_framework,Translation");
    println!("cargo:rustc-cfg=translate_shim");
}
