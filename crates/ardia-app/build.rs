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

fn compile_swift_static_lib(
    sources: &[PathBuf],
    module_name: &str,
    lib_name: &str,
    target: &str,
    out_dir: &str,
) -> bool {
    if sources.is_empty() {
        return false;
    }
    let library = Path::new(out_dir).join(format!("lib{lib_name}.a"));
    Command::new("xcrun")
        .args([
            "swiftc",
            "-parse-as-library",
            "-emit-library",
            "-static",
            "-module-name",
            module_name,
            "-target",
            target,
            "-O",
            "-swift-version",
            "5",
            "-o",
        ])
        .arg(&library)
        .args(sources)
        .status()
        .is_ok_and(|status| status.success())
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(translate_shim)");
    println!("cargo:rustc-check-cfg=cfg(credential_exchange_shim)");
    println!("cargo:rerun-if-changed=swift/translate");
    println!("cargo:rerun-if-changed=swift/credential_exchange");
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
    let translate_sources = swift_sources(&Path::new(&manifest).join("swift/translate"));
    let translate_target = format!("{arch}-apple-macos12.0");
    let translate_built = compile_swift_static_lib(
        &translate_sources,
        "ArdiaTranslate",
        "ardia_translate",
        &translate_target,
        &out_dir,
    );
    if !translate_sources.is_empty() && !translate_built {
        println!(
            "cargo:warning=swiftc couldn't build the translation shim, so page translation is off"
        );
    }

    let cred_sources = swift_sources(&Path::new(&manifest).join("swift/credential_exchange"));
    let cred_target = format!("{arch}-apple-macos14.0");
    let cred_built = compile_swift_static_lib(
        &cred_sources,
        "ArdiaCredentialExchange",
        "ardia_credential_exchange",
        &cred_target,
        &out_dir,
    );
    if !cred_sources.is_empty() && !cred_built {
        println!(
            "cargo:warning=swiftc couldn't build the credential exchange shim, so native credential import is off"
        );
    }

    if !translate_built && !cred_built {
        return;
    }

    println!("cargo:rustc-link-search=native={out_dir}");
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
    if translate_built {
        println!("cargo:rustc-link-lib=static=ardia_translate");
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,Translation");
        println!("cargo:rustc-cfg=translate_shim");
    }
    if cred_built {
        println!("cargo:rustc-link-lib=static=ardia_credential_exchange");
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,AuthenticationServices");
        println!("cargo:rustc-cfg=credential_exchange_shim");
    }
}
