//! pkg — minimal package installer CLI.
//!
//!   pkg install <url> [store]   fetch+verify+extract a tarball; append manifest
//!   pkg list [store]            show the manifest
//!
//! Default store is /opt — an overlayfs-backed, persistent, live-visible tree
//! (see S01overlay). Files installed there survive reboot and are usable at once.

use pkg::{install, read_manifest};
use std::path::Path;

const DEFAULT_STORE: &str = "/opt";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("install") => {
            let Some(src) = args.get(2) else {
                eprintln!("usage: pkg install <url> [store]");
                std::process::exit(2);
            };
            let store = args.get(3).map(String::as_str).unwrap_or(DEFAULT_STORE);
            match install(src, Path::new(store)) {
                Ok(m) => {
                    println!("installed into {store}; {} package(s) in manifest", m.entries.len());
                    if let Some(e) = m.entries.last() {
                        println!("  + {} ({} files) sha256:{}", e.name, e.files, &e.sha256);
                    }
                }
                Err(e) => {
                    eprintln!("pkg: install failed: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some("list") => {
            let store = args.get(2).map(String::as_str).unwrap_or(DEFAULT_STORE);
            for e in read_manifest(Path::new(store)).entries {
                println!("{}\t{} files\tsha256:{}", e.name, e.files, e.sha256);
            }
        }
        _ => {
            eprintln!("usage: pkg <install <url> [store] | list [store]>");
            std::process::exit(2);
        }
    }
}
