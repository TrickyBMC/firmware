//! bmc-identify — print a JSON board fingerprint and match the in-image table.
//!
//! Reads AST SoC registers via /dev/mem (needs root). The board table is baked
//! into the binary from boards.toml at build time.

use bmc_identify::{match_board, submit_blob, BoardTable, Fingerprint};
use std::fs;

const BOARDS_TOML: &str = include_str!("../boards.toml");

const SCU_BASE: u64 = 0x1E6E_2000;
const SCU_STRAP: u64 = 0x1E6E_2070;
const SCU_SILICON_REV: u64 = 0x1E6E_207C;
const GPIO_BASE: u64 = 0x1E78_0000;
const GPIO_DATA: u64 = 0x1E78_0000;

/// Read one 32-bit register via /dev/mem by mmapping its 4 KiB page.
fn read_reg(page_base: u64, addr: u64) -> std::io::Result<u32> {
    use std::os::unix::io::AsRawFd;
    let page = 0x1000usize;
    // Guard the unsafe offset: addr must sit within [page_base, page_base+page-4].
    if addr < page_base || (addr - page_base) as usize + 4 > page {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "register address outside the mapped page",
        ));
    }
    let f = fs::OpenOptions::new().read(true).open("/dev/mem")?;
    unsafe {
        let p = libc::mmap(
            std::ptr::null_mut(),
            page,
            libc::PROT_READ,
            libc::MAP_SHARED,
            f.as_raw_fd(),
            page_base as libc::off_t,
        );
        if p == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        let off = (addr - page_base) as usize;
        let v = std::ptr::read_volatile((p as *const u8).add(off) as *const u32);
        libc::munmap(p, page);
        Ok(v)
    }
}

fn dt_string(name: &str) -> String {
    fs::read(format!("/proc/device-tree/{name}"))
        .map(|b| {
            String::from_utf8_lossy(&b)
                .trim_end_matches('\0')
                .replace('\0', " ")
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

fn unit_mac() -> Option<String> {
    fs::read_to_string("/sys/class/net/eth0/address")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn main() {
    let silicon_rev = read_reg(SCU_BASE, SCU_SILICON_REV).unwrap_or_else(|e| {
        eprintln!("bmc-identify: cannot read /dev/mem ({e}); run as root");
        std::process::exit(2);
    });
    let scu_strap = read_reg(SCU_BASE, SCU_STRAP).unwrap_or(0);
    let gpio_data = read_reg(GPIO_BASE, GPIO_DATA).unwrap_or(0);

    let fp = Fingerprint {
        silicon_rev,
        scu_strap,
        gpio_data,
        dt_model: dt_string("model"),
        dt_compatible: dt_string("compatible"),
        unit_mac: unit_mac(),
    };

    println!("{}", serde_json::to_string_pretty(&fp).unwrap());
    println!("key: {}", fp.key());

    let table = BoardTable::parse(BOARDS_TOML).expect("built-in boards.toml must parse");
    match match_board(&fp, &table) {
        Some(b) => {
            println!("board: {}", b.model);
            if !b.notes.is_empty() {
                println!("notes: {}", b.notes);
            }
        }
        None => {
            println!("board: UNKNOWN — please submit this fingerprint so we can add it:");
            println!("  {}", submit_blob(&fp));
        }
    }
}
