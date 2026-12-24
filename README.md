# trickybmc-firmware

The base firmware image for **[TrickyBMC](https://github.com/trickybmc)** — a
from-scratch, mainline-Linux BMC firmware for ASPEED AST BMCs, starting with the
AST2300.

> Not affiliated with ASPEED, AMI, ASUS, or any other company. Trademarks are
> used only to describe compatibility. See [NOTICE](NOTICE).

## Status: boot proven, firmware WIP

A from-scratch **mainline Linux 6.12 boots to userspace on real AST2300 silicon**,
loads a board device tree, and brings up the USB device controller (gadget) via
mainline's `aspeed-vhub` driver. That retires the two biggest feasibility
unknowns (does a modern kernel boot? does the USB controller come up?).

It is **not yet a usable firmware** — there is no BMC server, media, or
management stack here yet. See [`docs/`](docs/) for the design.

## `boot-spike/` — the proof, reproducible

A deliberately throwaway image used to prove the boot path:

- `aspeed-ast2300-z9ped16.dts` — board device tree (`aspeed-g4.dtsi` +
  AST2300 deltas; `compatible = "aspeed,ast2300","aspeed,ast2400"`).
- `spike.config` — kernel config fragment (appended DTB, initramfs, printk).
- `init.c` — a tiny static init that prints a marker to `/dev/kmsg`.
- `build.sh` — cross-builds a `zImage` + appended DTB and wraps a `uImage`
  (load/entry `0x40008000`). **Build inside a Linux container** — a macOS
  case-insensitive filesystem corrupts the kernel source tree.

The spike is booted brick-safely by writing the `uImage` to empty upper flash and
pointing the bootloader at it, then reading the kernel log buffer back over the
host P2A bridge (there is no accessible serial console on the reference board).
The bootloader region is never written. See the hardware repo for the recovery
tooling and runbook.

## Design

- [`docs/custom-firmware-design.md`](docs/custom-firmware-design.md) — the
  stage-2 firmware: USB gadget, network-backed virtual media, persistence, board
  self-identification.
- [`docs/firmware-kvm-design.md`](docs/firmware-kvm-design.md) — the shared KVM
  server/protocol (the on-BMC backend of the TrickyBMC viewer).

## Safety

Reading a BMC is safe; writing its flash is not. Every flash write needs a
verified full backup and a proven recovery path first, and must never touch the
bootloader region. See [`AGENTS.md`](AGENTS.md).
