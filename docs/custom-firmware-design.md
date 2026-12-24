# asmb6-openbmc custom firmware (stage 2): a from-scratch image with network virtual media

Date: 2026-12-22. Status: draft, waiting for the user's approval. Pairs with the stock-MVP design
(`2026-12-22-firmware-kvm-design.md`, whose Part B is the Rust KVM/HID/media daemon) and the
viewer-side shared-API spec. Sequenced **after** the viewer proves basic KVM on stock firmware.

> **Boot spike — PROVEN (2026-12-22).** Goal 1 and the key UDC risk are retired: a from-scratch
> mainline **Linux 6.12** booted to userspace on this exact AST2300 A1, loaded our board device tree,
> and the mainline **`aspeed-vhub` UDC initialized on real silicon** (`Initialized virtual hub in
> USB2 mode`). Read back headlessly over P2A from `__log_buf`; BMC restored to stock afterward.
> Method + evidence: KB `47535fbe` (boot), `3889dc8b` (env override at 0x30000), `1db8b56f` (p2a
> erase/reset gotchas). This de-risks the whole stage; it is still sequenced after the stock MVP.

## Intent / why

Stock AMI firmware can only do *client-redirected* media: the image comes from the operator's
machine. A from-scratch modern-Linux image makes the **BMC itself the media source**, so it can
mount boot/install media directly from NFS, HTTP/HTTPS, S3 (presigned URL) or iSCSI — unattended, no
client — while still serving the same browser KVM and browser-file media as the stock MVP. One page,
a second backend that adds network media and a persistent on-flash package store. Everything we
write is **Rust** userspace; the kernel, u-boot and busybox are upstream **C** we assemble and
configure, not rewrite.

## Goals

1. Boot a mainline Linux on this board's AST2300.
2. USB **gadget**: mass-storage + HID (boot keyboard + absolute mouse) enumerate on the host.
3. Serve the shared HTTP/WS API — video relay, HID, browser-file media — i.e. Part B of the paired
   doc, unchanged.
4. **Network virtual media**: one USB mass-storage gadget whose backing store is a pluggable source —
   - NFS / CIFS(SMB): mount the share, loop-mount the ISO, back the gadget with the file.
   - iSCSI: BMC is the initiator, back the gadget with `/dev/sdX`.
   - HTTP/HTTPS, and S3 via a presigned GET URL: a small Rust NBD server turns each block read into
     an HTTP **Range** request, with read-ahead + a small cache, exposed as `/dev/nbd0`.
   - Browser file (the MVP's `/ws/media` bridge): the same `/dev/nbd0` path.
5. **Persistent package store on flash**: read-only squashfs base + `overlayfs` whose upper dir is a
   writable **UBIFS** partition carved from the ~16 MB of upper flash stock leaves empty. A package
   is a self-contained static-musl Rust binary (zero shared-lib deps), so the installer is a ~200-line
   Rust tool: fetch a signed tarball (HTTP/NFS), verify, extract into the overlay, record a manifest.
   No dependency resolver.
6. **Brick-safe**: never write u-boot (flash `0x0–0x3FFFF`) or the base rootfs from the running BMC;
   the package partition is the only self-written region. Recovery is host P2A (read+write proven,
   KB `f280ca65`/`39d2070`).
7. **Board self-identification & fingerprint reporting.** The ASMB6 module is reused across many ASUS
   boards and the BMC has no FRU/board-ID (KB `e70e0ee8`), so the firmware must (a) identify the board
   it is on from a built-in **board table** keyed by a runtime **fingerprint**, and (b) let anyone
   running this on an unknown board emit that fingerprint and submit it, so the table grows by
   crowdsourcing. The fingerprint is everything the BMC *can* read itself: SCU hardware strap
   (`0x1E6E2070`), silicon revision (`0x1E6E207C`), the GPIO input-strap dump (GPIO block `0x1E780000`,
   baseline `33e091ad`), the DT `model`/`compatible`, and — when a cooperating host agent can supply it
   — the host DMI identity (`559ab726`). A `bmc-identify` command + a read-only HTTP/JSON endpoint print
   it; on an unrecognised board the firmware logs "unknown board — please submit this fingerprint" with
   a copy-paste blob. **Per-unit fields (baseboard serial, SMBIOS UUID) are redacted by default** from
   anything meant to be submitted/shared; only model-level identifiers go in the table.

## Non-goals (this stage)

Replacing u-boot; rewriting kernel/busybox in Rust; writable remote media; the multi-BMC gateway;
Redfish; power/sensors (later milestones). HTTPS/auth hardening beyond the shared-API design.
**Larger replacement flash modules** (A/B slots, on-flash stock restore) are explicitly out of scope:
the baseline target is the **stock 32 MB ASMB6 module**, so the flash layout and store are sized for
that part (decision 2026-12-22). A bigger module is a later product direction, not a design assumption.

## Anti-goals (failure even if it works)

- Any self-write path that can brick u-boot or the base image.
- Buffering a whole ISO in RAM (RAM is ~112 MB; all sources stream byte ranges).
- AMI/vendor bytes crossing the page/server boundary.
- A heavyweight apt-style package manager; churny flash writes (logs/state live on tmpfs).
- An **unauthenticated** root console on any host-reachable channel (see Console & auth posture).

## Constraints

- 32 MB NOR total, ~112 MB RAM, slow ARM926. Realistic writable store on NOR is 8–16 MB; for more,
  back the package store with network storage instead.
- **Serial exists, it just isn't conveniently broken out here.** Stock runs its console on
  `ttyS4`@38400 (UART5, `0x1e784000`, the `DEBUGUART1` header), which may need a teardown/solder to
  reach on this chassis. The AST2300 also has the **LPC VUART** (a 16550 dual-ported onto the host LPC
  bus); stock leaves it unbridged, but our firmware enables it for a host-reachable BMC console with no
  teardown. So bring-up has real console options and none requires cutting the board — see
  **Console, logging & bring-up access**.
- The AST2300 USB device controller is **register-identical to the AST2400 vHub that mainline's
  `aspeed-vhub` already drives** (KB `943319a4`): base 0x1e6a0000, IRQ 5, SCU clock/reset bit 14 at
  0x1e6e2000, same register map and 5 ports. So this is **not** a driver port — it is a device-tree
  node (+ optional `ast2300` compatible alias). The only residual unknown is AST2300-**A1 PHY / clock
  init** on a mainline boot, which the boot spike has now PROVEN (2026-12-22, KB `47535fbe`). Porting AMI's GPL `usbe`/`usb1_hw` is a
  fallback only if an A1 PHY quirk surfaces.
- NOR: 64 KB-sector erase, ~100 K cycles, slow writes → UBIFS/JFFS2 wear-levelling, occasional
  installs only.

## Console, logging & bring-up access

Decided 2026-12-22. This board has no convenient physical serial, so console access is designed in,
not scavenged.

**Primary console — LPC VUART (host-reachable, no teardown).** The AST2300's LPC block has a 16550
(`0x1e787000`) that is dual-ported: it appears to the host as a legacy COM port on the LPC bus and to
the BMC as `ttyVUART0` (mainline `8250_aspeed_vuart`). Stock AMI does **not** bridge it (probed
2026-12-22: the VUART core is alive and 8N1, but enable bit `GCRA[0]` is clear and its I/O address /
SIRQ don't map to a host COM — KB `e138b779`). Our firmware enables it: set `GCRA[0]`, point
`ADDRL`/`ADDRH` at a **free** host port (`0x3E8`/COM3 or `0x2E8`/COM4 — `0x3F8`/`0x2F8` are already the
board's SuperIO COM1/COM2), set the SIRQ, and run a console on `ttyVUART0`. The host then opens that
COM port for a BMC console, available before the BMC network is up (so it beats netconsole for early
bring-up); it needs only the host powered with its LPC active.

**Console & auth posture (the VUART is software-reachable from the host, not physical-access-gated).**
Because any process with root on the *host* can open that COM port, an unauthenticated root console
there would collapse the host↔BMC trust boundary — a bad default for firmware other people flash.
Therefore:
- **Release images:** an **authenticated** getty (login prompt, firmware user DB) on `ttyVUART0` and
  on the physical UART. No free root.
- **Dev / bring-up builds:** a build-time flag (e.g. `CONSOLE_AUTOLOGIN=1`) may drop straight to a root
  shell for convenience; it is **off** in anything published or run in production.
- **u-boot:** its prompt is unauthenticated and can read/write flash (brick risk). For release, keep
  u-boot's console on the **physical** UART only (or set a u-boot password); leaving it on the VUART is
  a dev-only convenience.

**Gold-standard console — physical `DEBUGUART1` / `ttyS4`@38400** if/when the header is reached: gives
the u-boot prompt and the earliest kernel messages interactively, independent of the host. Our kernel
sets `console=ttyS4,38400` to match. A nice-to-have, not a dependency.

**Logging (layered, so a boot that dies before the network is still recoverable):**
- **netconsole** — primary live headless log, from NIC-driver probe onward (kernel-level, earlier than
  any userspace logger).
- **ramoops / pstore** (`CONFIG_PSTORE` + a reserved RAM region) — the kernel dumps `dmesg` on panic;
  it survives a warm reset and is read on the next boot **or** scraped via P2A, so a pre-network panic
  isn't lost. This, not syslog, is the answer to "capture a boot that dies before the network."
- **remote syslog** — busybox `syslogd -R` + `klogd` once userspace+network are up; flushes the whole
  ring buffer (incl. early boot) to a collector and streams thereafter. A steady-state / iteration
  tool, **not** an early-boot tool (it can't exist before the network, so it shares netconsole's blind
  spot and runs strictly later).
- Post-mortem **P2A `__log_buf` read** remains available any time (what the boot spike used).

## Approaches

**Media backing — chosen: one gadget, pluggable backend.** The host always sees a single
`mass_storage` gadget; the source (browser-NBD, NFS loop file, iSCSI `/dev/sdX`, HTTP/S3 NBD) is a
swappable backend that produces a file or block device. *Rejected:* a separate gadget per source
(enumeration churn, more host-side state); FUSE-loopback for S3 (fragile under a gadget backing).
This mirrors OpenBMC's proxy-vs-legacy virtual-media split (prior art: it already mounts NFS/HTTPS
directly), so the design is well-trodden.

**Persistence — chosen: squashfs base + overlayfs on UBIFS.** Clean rollback (erase overlay → back
to base), brick-safe, and installs persist. *Rejected:* a writable rootfs (no clean rollback, brick
risk); tmpfs-only (not persistent).

**USB UDC driver — decided: reuse mainline `aspeed-vhub`.** The survey (KB `943319a4`) showed the
AST2300 block is the AST2400 vHub register-for-register, so we add a DT node (`reg = <0x1e6a0000 ...>`,
IRQ 5, `aspeed,vhub-downstream-ports = 5`, `aspeed,vhub-generic-endpoints = 21`, SCU bit 14
clock/reset) and either reuse `compatible = "aspeed,ast2400-usb-vhub"` or add a one-line `ast2300`
alias. Functions are the stock upstream composite: two `g_mass_storage` + one `f_hid`. *Rejected:*
porting AMI's proprietary (non-gadget-API) `usbe`/`usb1_hw` stack — kept only as a fallback if an
AST2300-A1 PHY quirk surfaces on the boot spike.

## The how (decided)

Base: mainline Linux (aspeed g4 family) + AST2300 device tree for this board, u-boot kept from stock
for now, busybox userland, our Rust daemon (= paired doc Part B) plus the media backends and the
package installer. Media path: source backend → `/dev/nbd0` or loop file or `/dev/sdX` →
`mass_storage` gadget → host. Package path: squashfs base + UBIFS overlay + Rust installer. Identify
path: a small Rust `bmc-identify` reads the strap/GPIO/silicon/DT fingerprint, matches it against an
in-image board table (TOML/JSON keyed by a normalised fingerprint), applies the matched board's quirks
(GPIO/LED/fan-PWM/I²C overrides) if any, and on a miss emits a redacted submit-blob; the same data is a
read-only JSON endpoint in the shared API. The board table ships with this board (`Z9PE-D16` ⟷
`33e091ad`/`559ab726`) and grows by user submissions.

## Build sequencing — base image first, daemon droppable

Decided 2026-12-22. Build a self-hosting, networked, flash-resident base image **first, with no KVM
daemon in it**, but structured so the daemon (paired-doc Part B) drops in later as just another
package. Rationale: the **stock MVP already proves the KVM UX** (viewer + translator on stock
firmware), so embedding the daemon early de-risks nothing and only entangles it with the genuinely
risky boot/flash work; and once the base boots to a network shell you iterate on everything else
**live** (scp a new static binary onto the overlay and run it — no reflash). The daemon is a
static-musl binary with zero shared-lib deps, so "embedded" vs "dropped in" is a non-difference once
the base boots. The base reserves the daemon's hooks from day one (www area, gadget configfs scripts,
`/dev/nbd0` wiring) — embed-ready, not embedded.

Risk-ordered milestones (each independently verifiable; 1–3 are the brick-adjacent part and must be
solid, with host-P2A recovery proven, before anything rides on top):

| # | Milestone | Risk retired |
|---|---|---|
| 1 | uImage in upper flash, booted by stock u-boot (env @0x30000, spike-proven) | persistent boot, not just RAM-load |
| 2 | squashfs base rootfs (ro) mounts | rootfs-on-flash |
| 3 | UBI volume on upper-flash MTD + overlayfs (rw) | the one self-write region; wear / rollback |
| 4 | busybox init → udhcpc → dropbear + VUART console | **network shell / host console = iterate live after here** |
| 5 | configfs gadget enumerates dummy mass-storage + HID on the host | `aspeed-vhub` gadget stack on our kernel |
| 6 | `bmc-identify` + package installer | board table + overlay package flow |
| 7 | drop the KVM/HID/media daemon in as a package | → stage 2 (paired doc Part B) |

## Base image contents

Everything we write is Rust (static musl); the kernel, u-boot and busybox are upstream C we assemble.

**Upstream C, assembled:**
- **Linux 6.12** (aspeed g4 + this board's AST2300 DT, appended DTB). Config must include: squashfs,
  overlayfs, MTD/UBI/UBIFS, SPI-NOR (FMC), `aspeed-vhub` + libcomposite + `f_mass_storage` + `f_hid`,
  `CONFIG_NETCONSOLE`, `CONFIG_PSTORE` + ramoops, `8250_aspeed_vuart`, ftgmac100, configfs, tmpfs,
  loop; and for stage 2: NBD, iso9660/udf, nfs/cifs, crypto.
- **u-boot:** keep stock for now (boot our uImage via the 0x30000 env).
- **BusyBox** (static): init+inittab, ash, mount, mdev, udhcpc, ip, ping, wget, vi, tar/gzip,
  sha256sum, syslogd/klogd, devmem, top/ps/free, insmod/modprobe.

**Upstream C, extra (static):**
- **dropbear** (sshd + scp) — the network shell; essential given no easy physical serial.
- **mtd-utils / UBI tools:** `ubiformat`, `ubiattach`, `ubimkvol`, `mkfs.ubifs`, `flashcp`, `mtdinfo`.
- **ca-certificates** bundle + busybox **ntpd** (clock) — needed once HTTPS/S3 media lands (stage 2);
  small, fine to include early.

**Our Rust (static musl — the "packages"):**
- `bmc-identify` (fingerprint + board table; redacts per-unit fields).
- package installer (~200 lines: fetch → verify → extract to overlay → manifest).
- *(stage 2)* the KVM/HID/media daemon — built now, embedded later.

Deliberately **out** of the base: host-side tools (p2a / mtddump), i2c-tools / usbutils (sensors /
later), any apt-style manager.

## What's left to the builder

- Kernel config + device tree for this board's AST2300; the u-boot boot strategy; the UDC driver decision (RESOLVED: reuse aspeed-vhub, proven by the spike).
- The NBD read-ahead/cache sizing for HTTP/S3; the package manifest format and signing.
- VUART host-port + SIRQ selection (must avoid the SuperIO COM1/COM2) and the `CONSOLE_AUTOLOGIN` dev-flag plumbing; whether u-boot gets a password or stays off the VUART for release.
