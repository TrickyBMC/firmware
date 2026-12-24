# AGENTS.md — TrickyBMC firmware repo

Guidance for any coding agent (and humans) working here. Agent-agnostic: no
specific tool is assumed.

## What this repo is

The base firmware image for TrickyBMC — mainline Linux + device tree + bootloader
+ BusyBox userland for ASPEED AST BMCs (AST2300 first), plus the on-BMC server
that serves the TrickyBMC viewer protocol. Not affiliated with ASPEED/AMI/ASUS;
see `NOTICE`.

## Non-negotiable rules

1. **No vendor trademarks in names** (dirs, files, crates, products). Use
   ASPEED/AST/AMI/MegaRAC/ASUS/ASMB only as factual compatibility statements.
2. **No secrets or personal data.** Never commit IPs, credentials, emails, SSH
   keys, device serials/UUIDs, or a specific unit's MAC. A device tree carries a
   board *model* string only — never a unit's MAC/serial.
3. **No vendor binaries.** No vendor firmware images, BIOS blobs, or decompiled
   vendor code. Original (clean-room) work + upstream OSS (Linux, U-Boot,
   BusyBox) under their own licenses.
4. **Flashing is dangerous — this is firmware.** Any procedure that writes a
   BMC's flash must: take a verified full backup first, have a proven recovery
   path, and **never write the bootloader region**. Fans must fail to maximum,
   never off (thermal safety on an unknown board).

## Building

The boot spike cross-builds for ARMv5 (ARM926EJ-S). **Build inside a Linux
container** — a macOS case-insensitive filesystem silently corrupts case-colliding
kernel source files. See `boot-spike/build.sh`.

## Working here: hooks & CI

- **Enable the pre-commit hook once per clone:** `git config core.hooksPath .githooks`.
  It runs the secret/PII scrub (and, in the hardware repo, `cargo fmt --check`)
  before each commit. Bypass only in an emergency with `git commit --no-verify`.
- **PRs run lightweight validation** (`.github/workflows/ci.yml`): the scrub as an
  enforced backstop, plus build/clippy/test or shellcheck. No artifacts are built.
- **Releases are cut from semver tags** (`.github/workflows/release.yml`):
  `git tag v0.1.0 && git push origin v0.1.0` builds and publishes the artifacts.
  Nothing heavy runs on an ordinary push.
- **Supply chain:** third-party Actions are pinned by commit SHA and bumped by
  Dependabot; workflows request least-privilege `permissions`.
