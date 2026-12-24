//! `provision resolve --overlay <dir> [--env-key <s>] [--dhcp-key <s>]`
//! Prints `USE_KEY` or `NEED_PASSWORD`. The init script acts on the result:
//! `NEED_PASSWORD` triggers the generated-password fallback.

use std::path::PathBuf;
use std::process::ExitCode;

use provision::{resolve, Decision};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("resolve") {
        eprintln!("usage: provision resolve --overlay <dir> [--env-key <s>] [--dhcp-key <s>]");
        return ExitCode::from(2);
    }

    let mut overlay: Option<PathBuf> = None;
    let mut env_key: Option<String> = None;
    let mut dhcp_key: Option<String> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--overlay" => {
                overlay = args.get(i + 1).map(PathBuf::from);
                i += 2;
            }
            "--env-key" => {
                env_key = args.get(i + 1).cloned();
                i += 2;
            }
            "--dhcp-key" => {
                dhcp_key = args.get(i + 1).cloned();
                i += 2;
            }
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::from(2);
            }
        }
    }

    let Some(overlay) = overlay else {
        eprintln!("--overlay is required");
        return ExitCode::from(2);
    };

    // Treat an empty string as absent (udhcpc/env export an unset option as "").
    let env_key = env_key.filter(|s| !s.trim().is_empty());
    let dhcp_key = dhcp_key.filter(|s| !s.trim().is_empty());

    match resolve(&overlay, env_key.as_deref(), dhcp_key.as_deref()) {
        Ok(Decision::UseKey) => {
            println!("USE_KEY");
            ExitCode::SUCCESS
        }
        Ok(Decision::NeedPassword) => {
            println!("NEED_PASSWORD");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("provision: {e}");
            ExitCode::from(1)
        }
    }
}
