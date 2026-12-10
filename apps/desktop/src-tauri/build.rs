use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=AGENT_HUD_UPDATE_URL");
    println!("cargo:rerun-if-env-changed=AGENT_HUD_UPDATE_PUBKEY");
    setup_gnu_windres_shim_if_needed();
    tauri_build::build()
}

fn setup_gnu_windres_shim_if_needed() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "gnu" {
        return;
    }

    let Ok(out_dir) = env::var("OUT_DIR") else {
        return;
    };
    if !out_dir.contains(' ') {
        return;
    }

    let Some(real_windres) = find_real_windres() else {
        return;
    };

    let shim_dir = PathBuf::from(&out_dir).join("windres_shim");
    if fs::create_dir_all(&shim_dir).is_err() {
        return;
    }

    let shim_rs = shim_dir.join("windres.rs");
    let shim_exe = shim_dir.join("windres.exe");

    let shim_code = r#"
use std::env;
use std::process::{exit, Command, Stdio};

fn norm(s: &str) -> String {
    s.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()
}

fn main() {
    let real = env::var("AGENT_HUD_REAL_WINDRES").expect("AGENT_HUD_REAL_WINDRES missing");
    let out_dir = env::var("AGENT_HUD_WINDRES_OUT_DIR").expect("AGENT_HUD_WINDRES_OUT_DIR missing");
    let out_norm = norm(&out_dir);
    let prefix = format!("{out_norm}\\");

    let mut rewritten_any = false;
    let mut args = Vec::new();
    for raw_arg in env::args().skip(1) {
        let arg_norm = norm(&raw_arg);
        if arg_norm == out_norm {
            args.push(".".to_string());
            rewritten_any = true;
        } else if arg_norm.starts_with(&prefix) {
            let rel = &raw_arg.replace('/', "\\")[prefix.len()..];
            args.push(rel.to_string());
            rewritten_any = true;
        } else {
            args.push(raw_arg);
        }
    }

    let mut cmd = Command::new(&real);
    cmd.args(&args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    if rewritten_any {
        cmd.current_dir(&out_dir);
    }

    match cmd.status() {
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(err) => {
            eprintln!("windres shim failed launching {real}: {err}");
            exit(1);
        }
    }
}
"#;

    if !shim_exe.exists() {
        if fs::write(&shim_rs, shim_code).is_err() {
            return;
        }
        let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
        let ok = Command::new(rustc)
            .arg(&shim_rs)
            .arg("-o")
            .arg(&shim_exe)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return;
        }
    }

    let old_path = env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![shim_dir];
    paths.extend(env::split_paths(&old_path));
    if let Ok(joined) = env::join_paths(paths) {
        env::set_var("PATH", joined);
        env::set_var("AGENT_HUD_REAL_WINDRES", real_windres);
        env::set_var("AGENT_HUD_WINDRES_OUT_DIR", out_dir);
    }
}

fn find_real_windres() -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        if dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "windres_shim")
        {
            continue;
        }
        let candidate = Path::new(&dir).join("windres.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
