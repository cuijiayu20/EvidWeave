use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/EvidWeave.ico");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let src_ico = manifest_dir.join("assets").join("EvidWeave.ico");
    if !src_ico.is_file() {
        return;
    }

    // Copy icon into OUT_DIR so Windows resource compilers (windres/rc.exe) only touch
    // OUT_DIR and never stumble on non-ASCII characters in the source repository path.
    let dst_ico = out_dir.join("EvidWeave.ico");
    fs::copy(&src_ico, &dst_ico).expect("copy EvidWeave.ico to OUT_DIR");

    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "2.0.9".into());
    let nums: Vec<u16> = version
        .split('.')
        .filter_map(|p| p.parse::<u16>().ok())
        .collect();
    let (v0, v1, v2) = (
        nums.first().copied().unwrap_or(2),
        nums.get(1).copied().unwrap_or(0),
        nums.get(2).copied().unwrap_or(9),
    );

    let rc_content = format!(
        r#"1 ICON "EvidWeave.ico"
1 VERSIONINFO
FILEVERSION {v0},{v1},{v2},0
PRODUCTVERSION {v0},{v1},{v2},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "080404b0"
        BEGIN
            VALUE "CompanyName", "EvidWeave"
            VALUE "FileDescription", "EvidWeave Research Workbench"
            VALUE "FileVersion", "{version}.0"
            VALUE "InternalName", "EvidWeave"
            VALUE "OriginalFilename", "EvidWeave.exe"
            VALUE "ProductName", "EvidWeave"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0804, 1200
    END
END
"#
    );
    let rc_path = out_dir.join("evidweave.rc");
    fs::write(&rc_path, rc_content).expect("write evidweave.rc");

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "gnu" {
        let obj_path = out_dir.join("evidweave_res.o");
        for tool in ["x86_64-w64-mingw32-windres", "windres"] {
            if let Ok(status) = Command::new(tool)
                .current_dir(&out_dir)
                .args(["-O", "coff", "-i", "evidweave.rc", "-o", "evidweave_res.o"])
                .status()
            {
                if status.success() && obj_path.is_file() {
                    println!("cargo:rustc-link-arg-bins={}", obj_path.display());
                    return;
                }
            }
        }
        println!("cargo:warning=windres not found; skipping Windows icon/version resource embedding");
    } else if target_env == "msvc" {
        let res_path = out_dir.join("evidweave.res");
        let mut rc_candidates = vec![PathBuf::from("rc.exe")];
        let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
        if let Ok(entries) = fs::read_dir(&kits) {
            let mut versions: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("x64").join("rc.exe"))
                .filter(|p| p.is_file())
                .collect();
            versions.sort();
            versions.reverse();
            rc_candidates.extend(versions);
        }
        for rc_tool in rc_candidates {
            if let Ok(status) = Command::new(&rc_tool)
                .current_dir(&out_dir)
                .args(["/nologo", "/fo", "evidweave.res", "evidweave.rc"])
                .status()
            {
                if status.success() && res_path.is_file() {
                    println!("cargo:rustc-link-arg-bins={}", res_path.display());
                    return;
                }
            }
        }
        println!("cargo:warning=rc.exe not found; skipping Windows icon/version resource embedding");
    }
}
