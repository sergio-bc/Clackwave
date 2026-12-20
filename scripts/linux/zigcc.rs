// Minimal cc-driver wrapper: invokes `zig cc -target x86_64-linux-gnu.2.28 <args>` so rustc/cargo
// can use Zig as the cross linker for x86_64-unknown-linux-gnu on a Windows host.
use std::env;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let exe_dir = env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."));
    let zig = env::var_os("CLACKWAVE_ZIG_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| exe_dir.join("zig-windows-x86_64-0.13.0").join("zig.exe"));
    let target = env::var("CLACKWAVE_ZIG_TARGET").unwrap_or_else(|_| "x86_64-linux-gnu.2.28".to_string());
    let mut cmd = Command::new(&zig);
    cmd.arg("cc").arg("-target").arg(&target);
    if env::var_os("ZIG_GLOBAL_CACHE_DIR").is_none() {
        if let Some(d) = exe_dir.parent() {
            let base = d.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| d.to_path_buf());
            let temp = env::var_os("TEMP").map(PathBuf::from).unwrap_or_else(|| base.clone());
            let cache = temp.join("zig-cache");
            cmd.env("ZIG_GLOBAL_CACHE_DIR", cache.join("global"));
            cmd.env("ZIG_LOCAL_CACHE_DIR", cache.join("local"));
        }
    }
    cmd.args(env::args_os().skip(1));
    match cmd.status() {
        Ok(s) => ExitCode::from(s.code().unwrap_or(1) as u8),
        Err(e) => {
            eprintln!("zigcc: failed to run {}: {e}", zig.display());
            ExitCode::from(1)
        }
    }
}
