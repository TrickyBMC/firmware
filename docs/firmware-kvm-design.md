# asmb6-openbmc side of the browser KVM: stock iUSB media protocol + custom-firmware daemon

Date: 2026-12-22. Status: draft, waiting for the user's approval. Paired with the viewer-side
design at `../asmb6-kvm-viewer/docs/superpowers/specs/2026-12-21-viewer-design.md` (the shared
HTTP/WS API lives there; this doc owns the BMC/firmware side and does not restate it).

## Why / scope

The user wants a full browser KVM (video, keyboard, mouse, virtual media), built stock-first then
ported to custom firmware. The page talks only to the shared API; two backends serve it: the
**translator** (Rust, rides on stock firmware — the viewer session's repo) and, later, the
**firmware daemon** (Rust, in our custom image). This doc has two parts:

- **Part A — stock iUSB virtual-media protocol.** MVP-critical: the translator needs it to bridge
  `/ws/media/cd` to the stock BMC's iUSB service. This is reference the translator builder consumes.
- **Part B — custom-firmware KVM daemon (stage 2).** How our image serves the same API with no AMI
  code. Deferred by the user, documented now so the API choices are validated against it.

Goals, non-goals, anti-goals and constraints: inherit the viewer spec's. Additions specific to this
side are called out below.

---

## Part A — Stock virtual media: SCSI-over-IUSB redirection (for the MVP translator)

Verified from the AMI GPL source (`usbe-1.19.0-src/data/{iusb.h,scsi.h}`,
`iUSB-1.8.0-src/data/iusb-scsi.c`); KB `8a43e236`. All multi-byte fields little-endian.

**Model.** The BMC presents a USB mass-storage device to the *host*. Each SCSI command the host
issues (via USB Bulk-Only Transport) the BMC forwards over TCP to the connected client as an
`IUSB_SCSI_PACKET`; the client executes it against the mounted image and returns data + SCSI status.
So the translator must act as a **minimal SCSI target** on the client side — not a plain block
server. Ports: **5120 = CD** (`IUSB_DEVICE_CDROM` 0x05), 5122 = FD (0x20), 5123 = HD (0x00).

**`IUSB_HEADER` (32 bytes)** — same header verified for HID (KB `8646462b`):

| Off | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | Signature | `"IUSB    "` (3 trailing spaces, 8 total) |
| 8 | 1 | Major | 1 |
| 9 | 1 | Minor | 0 |
| 10 | 1 | HeaderLen | 0x20 |
| 11 | 1 | HeaderCheckSum | `-(sum of bytes 8..) & 0xff` (same rule as HID) |
| 12 | 4 | DataPktLen | payload bytes following the header |
| 16 | 1 | ServerCaps | |
| 17 | 1 | DeviceType | 0x05 CD / 0x20 FD / 0x00 HD (+0x80 removable) |
| 18 | 1 | Protocol | `IUSB_PROTO_SCSI` 0x01 |
| 19 | 1 | Direction | `TO_REMOTE` 0x00 / `FROM_REMOTE` 0x80 |
| 20 | 1 | DeviceNo | |
| 21 | 1 | InterfaceNo | |
| 22 | 1 | ClientData | |
| 23 | 1 | Instance | |
| 24 | 4 | SeqNo | |
| 28 | 4 | Key | device lock key (from the lock step) |

**`IUSB_SCSI_PACKET`** = `IUSB_HEADER` + `u32 ReadLen` + `u32 TagNo` + `u8 DataDir`
(`READ_DEVICE` 0x01 / `WRITE_DEVICE` 0x02) + `SCSI_COMMAND_PACKET CommandPkt` (the CDB) +
`SCSI_STATUS_PACKET StatusPkt` {`OverallStatus, SenseKey, SenseCode, SenseCodeQ`} + `u32 DataLen` +
`u8 Data[]`. Max SCSI data per transfer = 64*2048 = **128 KiB** (`bot_if.h MAX_SCSI_DATA`).

**Connect / lock / auth flow** (confirmed from JViewer's `com/ami/iusb` classes, decompiled; KB
`f61239f0`). Per device, before the SCSI loop:
1. TCP-connect to the device port (5120 CD / 5122 FD / 5123 HD). Buffers little-endian. (JViewer can
   use SSL per a flag; plain TCP is what we target.)
2. Send ONE auth packet — an `IUSB_SCSI_PACKET`, 160-byte buffer: the 32-byte IUSB header
   (deviceType 5 CD, protocol 1, direction FROM_REMOTE 0x80, `Instance` byte @off23 = device index),
   then the SCSI sub-header (data off 0..8 = ReadLen u32, TagNo u32, DataDir u8), then the CDB at
   packet off 41 (= data off 9): put the **AMI vendor opcode `0xF2` (AUTH_CMD)** there, `0x00` at
   packet off 62, and the **kvmtoken from packet off 63** (16 ASCII bytes, zero-padded to the end of
   the 160-byte packet — not length-prefixed or NUL-terminated). The kvmtoken is the `-kvmtoken`
   jnlp argument, **not** the `-webcookie`; the web cookie never goes to the media ports (KB
   `8515e50b`). (The header checksum at byte 11 is computed before the opcode/token are written, so
   the BMC tolerates it stale on auth.) The auth packet's dataPacketLen (header off12) = 128, so the
   whole packet is 32 + 128 = 160 bytes.
3. Receive the reply `IUSB_SCSI_PACKET`: CDB opcode (data off 9) == `0xF1` (DEVICE_REDIRECTION_ACK);
   `connectionStatus` = data byte @off30, **1 = accepted**. If not accepted, 24 ASCII bytes @data
   off31 = the IP of the client currently holding the device (busy — AMI is single-redirector).
4. Service `IUSB_SCSI_PACKET`s (host SCSI CDBs) until unmount; eject = START_STOP_UNIT (`0x1B`) with
   Lba (data off13) == 2; then TCP-close. Max 128 KiB (64*2048) per transfer.

The kvmtoken is the same one the KVM IVTP type-18 validate packet uses, so media reuses the existing
BMC session — no second credential, and nothing AMI-specific beyond this token crosses to the page.

**Minimal SCSI command set for a read-only CD** (opcodes from `scsi.h`; the client answers):

| Opcode | Cmd | Client response |
|---|---|---|
| 0x00 | TEST_UNIT_READY | good status if mounted; else NOT READY (sense 02/3A/00) |
| 0x03 | REQUEST_SENSE | return current sense data |
| 0x12 | INQUIRY | peripheral type 0x05 (CD-ROM), removable, vendor/product strings |
| 0x1A/0x5A | MODE_SENSE(6/10) | minimal page data; write-protected |
| 0x1B | START_STOP_UNIT | good status (no-op) |
| 0x1E | MEDIUM_REMOVAL | good status (allow/prevent no-op) |
| 0x23 | READ_FORMAT_CAPACITIES | current capacity |
| 0x25 | READ_CAPACITY | last LBA + block length 2048 |
| 0x28 | READ_10 | `LBA`, `len` → read `len*2048` bytes at `LBA*2048` from the image |
| 0x43 | READ_TOC | single data track TOC |

READ_10 is the hot path. **Mapping to `/ws/media/cd`:** a READ_10 (LBA, blocks) becomes a page read
request `{offset = LBA*2048, length = blocks*2048}`; the page's reply bytes go back as the packet's
`Data` with good status. INQUIRY/READ_CAPACITY/TOC/MODE_SENSE the translator answers itself from the
`mount {name,size,readonly}` metadata — they need no page round-trip. So the `/ws/media` contract
(`[u32 id][u64 offset][u32 len]` ↔ `[u32 id][u32 status][data]`) is exactly the READ_10 slice; the
rest of the SCSI target lives in the translator. Block size 2048 (CD); cap each page request at
128 KiB to match the BMC transfer size. Writable media (WRITE_10 0x2A) is a later milestone.

---

## Part B — Custom-firmware KVM daemon (stage 2)

One Rust daemon in the custom image serves the identical shared API over the network (not just
localhost like the translator). No AMI code. Three data paths plus HTTP.

### Approaches — video source (my call; recommend 2 for MVP-on-firmware, revisit 1)

The daemon must emit the 32-byte neutral video header, whose fields (YUV420 vs 444, VQ mode, JPEG /
advance table selectors, chroma-table mapping, src/dst dims) come straight from the VE's
`SEQ_CTRL`(0x004) and `COMPRESS_CTRL`(0x060) registers — the exact fields we dumped live
(`research/notes/p2a-live-dump.md`).

1. **Mainline `aspeed-video` V4L2 driver.** Upstream, maintained, already handles AST2400-class VE.
   But it *owns* the engine config and exposes a V4L2 JPEG stream; getting our header's VQ/table/
   dual-size metadata out of it means patching the driver or inferring from its controls. Best
   long-term (upstreamable), more work to match the header exactly.
2. **Port AMI's GPL `videocap`** (we have the source; drives this exact engine, fills a superset of
   our header already as its `VIDEO_HDR`). Fastest path to a faithful header on firmware; GPL, not
   upstreamable as-is. **Pick for the firmware MVP** — it already produces every field we need; swap
   to a cleaned-up mainline path later.
Either way the daemon reads compressed frames from the capture device and writes
`[32-byte header][payload]` to `/ws/kvm`; payload is the engine's bytes, untouched.

**Refresh / keyframe (backend difference, KB `46b0610b`).** On stock firmware, IVTP type 5
(REFRESH_VIDEO_SCREEN) does NOT force a full frame, but **pause (type 4) then resume (type 6) does**
— verified live on 1.18 (14522- then 38478-byte full 1080p frames follow a 4+6, vs 102/114-byte
deltas after a type 5). So the translator resyncs with 4+6, no reconnect needed. The firmware daemon
drives the VE directly and forces a real full capture. `refresh` is therefore "resync to a whole
picture" (best-effort), satisfied by 4+6 on stock and a forced capture on firmware — never "send
type 5".

### HID (keyboard + mouse) — USB gadget via configfs

- Compose a gadget with two HID functions: `hid.usb0` = boot keyboard (8-byte report) → `/dev/hidg0`;
  `hid.usb1` = **absolute** mouse → `/dev/hidg1`. The mouse report descriptor must match the wire
  report exactly: 1 byte buttons (bit0 L/1 R/2 M), 2×`u16` X/Y with **logical max 32767** and the
  ABSOLUTE flag, 1 byte wheel (i8). Keyboard = standard boot descriptor.
- The page's `[kind][report]` writes straight through: kind 1 → `/dev/hidg0`, kind 2 → `/dev/hidg1`.
  No AMI framing on firmware (that wrapping is translator-only).
- LEDs: the host's keyboard LED **output** report arrives on `/dev/hidg0`; the daemon reads it and
  emits the `leds {num,caps,scroll}` JSON. (The AST2300 USB device controller is `usbe`/`ast-usbhub`
  at 1e6a0000; mainline has the ast-vhub/udc driver — a stage-2 bring-up item.)

### Virtual media — mass-storage gadget backed by NBD

- Compose a `mass_storage` function (configfs, or `g_mass_storage`) into the same gadget, backed by
  **`/dev/nbd0`**. The daemon runs the NBD server for `/dev/nbd0` and bridges NBD read/write to the
  `/ws/media/{cd|fd|hd}` contract — NBD's `{offset,len}` ↔ the page block source maps essentially
  1:1, and the SCSI target emulation is then the kernel's job, not ours (the inverse of the stock
  translator, which must emulate SCSI itself).
- Read-only CD first (`ro=1`, removable). Per-read WS round-trips to the browser add latency on the
  boot path; acceptable for MVP, add read-ahead/caching later. Writable later.

### Serving, auth, TLS

- The daemon listens on the BMC's network interface, so — unlike the translator on localhost — it is
  **not** an automatic browser "secure context". Serve **HTTPS** with a self-signed cert (as stock
  does), HTTP only as a dev fallback on a trusted LAN. `POST /api/session` authenticates against the
  firmware's own user DB (not AMI's); `GET /api/info` → `server:"firmware"`; `GET /api/kvm` →
  `enabled:true` always; `/api/kvm/enable` is a translator-only no-op here.
- The built page is embedded in the daemon binary (like the translator), served from the www area.

### Fit with the rest of the firmware

Flash/recovery already proven (host P2A read+write, KB `f280ca65`/`39d2070`); the daemon + page +
gadget configs ship in the custom image. RAM ~112 MB and a slow ARM926 mean: decode stays in the
browser (done), the daemon only moves bytes, and we prefer the slim daemon over full bmcweb.

## Left to the builder

- Translator (viewer repo): implement Part A as the `/ws/media/cd` bridge + the self-answered SCSI
  commands. The connect/lock/auth handshake is now fully specified above (KB `f61239f0`).
- Firmware (this repo, stage 2): gadget configfs scripts; videocap port vs aspeed-video decision in
  code; NBD bridge; TLS cert handling; the AST2300 UDC/vhub bring-up on our kernel.

## Open questions for the user (surfaced at approval time)

- None that block the MVP. Stage-2 firmware choices above are my calls unless you want a say.
