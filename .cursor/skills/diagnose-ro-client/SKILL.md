---
name: diagnose-ro-client
description: Diagnose Windows Ragnarok Online client hangs, invisible windows, DX7/DX9/dgVoodoo/DXVK failures, Gepard crash logs, Windows-vs-Linux discrepancies, and updated game binaries using read-only live forensics, post-mortem crash analysis, static PE inspection, and binary diffing. Use when an RO client fails to open, stays running without a window, crashes with game_crash_log.txt, behaves differently across runners or OSes, or needs comparison against a newly patched executable.
---

# Diagnose RO Client

Read-only compatibility forensics for Windows Ragnarok Online clients running under RO-Launcher.
The goal is to prove which layer owns the failure — launcher, runner/Wine, prefix/registry,
graphics wrapper/DXVK, patcher, client configuration, anti-cheat, or the game binary itself —
before recommending or making any change.

## Hard Boundaries

- **Read-only inspection only.** Never modify, patch, hook, disable, spoof, or bypass the game
  executable, DLLs, anti-cheat (`gepard.dll`, `gameguard.des`), packets, or server validation.
- **Never execute untrusted or newly received binaries** just to inspect them. Start with static
  analysis (`file`, `sha256sum`, `objdump`, PE header inspection, `strings`).
- **Redact secrets.** Never print unredacted command lines, tokens, credentials, `gepard.register`
  contents, or complete `/proc/<pid>/environ` dumps into logs, issues, commits, or chat.
- **Respect sandbox and data boundaries.** Never commit files from `~/.local/share/ro-launcher/`,
  game directories, Wine prefixes, or crash dumps.

## Stage 1 — Layer Triage (Discard the Loudest Noise First)

Before chasing stderr messages, establish what actually happened to the target process:

1. Check RO-Launcher logs and UI state:
   - Did `[Launch] cliente detectado PID=<pid>` match the real game executable (`ragexe.exe`) or
     only the patcher? Check `server.executable_path`, `server.patcher_path`, and launch strategy
     (`Direct` vs `Patcher`).
   - Is the server still `"En juego"` (process alive under `ro-sessiond` subreaper) or did it exit?
2. Separate known benign noise from causal failures:
   - `winemenubuilder.exe ... (2)` and Mesa `WARNING: radv is not a conformant Vulkan implementation`
     are routine noise.
   - Missing Windows CLI utilities in older Wine (for example `timeout /t 2 /nobreak` from a
     patcher's temp cleanup `cmd /c ... & rmdir`) may be unrelated to the game client — verify what
     command actually invoked them (`strings -el` on the patcher) before blaming them.

## Stage 2 — Live Process Forensics (Hangs / Running Without a Window)

When the client is still alive (`"En juego"`), capture its state **before** terminating it:

```bash
# Process tree under ro-sessiond (avoid sharing credentials in args)
ps -o pid,ppid,stat,comm,args --ppid <supervisor_pid>

# CPU spin vs sleep, memory footprint, thread count, context switches
cat /proc/<pid>/status

# Safe subset of Wine/DXVK environment
tr '\0' '\n' < /proc/<pid>/environ | rg \
  '^(WINEPREFIX|WINE|WINESERVER|PROTONPATH|WINEESYNC|WINEFSYNC|WINEDLLOVERRIDES|DXVK_LOG_PATH|DXVK_CONFIG_FILE)='

# Loaded Windows modules (check whether ddraw/d3d9/d3d11/dxgi/gepard/WebView2Loader loaded)
rg -o '[^/ ]+\.(dll|exe)' /proc/<pid>/maps | sort -u
```

Cross-check `.ro-launcher-dxvk/logs` inside the prefix:
- **Empty DXVK log directory** while `ragexe.exe` is alive means the client hung **before** D3D9 /
  D3D11 device initialization (often missing initial graphics configuration or an early lock/dialog).
- **`ragexe_d3d11.log` + `ragexe_dxgi.log` present (no `ragexe_d3d9.log`)** means the client is
  running DirectDraw/DX7 through `dgVoodoo -> D3D11 -> DXVK`.
- **`ragexe_d3d9.log` present** means the client is running native Direct3D 9 straight through DXVK.

## Stage 3 — Client, Prefix & Graphics Configuration

Record exact binary and prefix identity before changing any variable:

```bash
sha256sum /path/to/Client/ragexe.exe /path/to/Client/gepard.dll /path/to/Client/*Launcher*.exe
file /path/to/Client/ragexe.exe /path/to/Client/gepard.dll
cat /path/to/prefix/.ro-launcher-prefix.json
```

Inspect graphics and anti-cheat state:
- **`savedata/OptionInfo.lua`:** check `RENDERSYSTEM` (`1` = DX7, `2` = DX9 on modern kRO
  clients), `DX9DEVICEID`, `DX9DEVICENAME`, `WIDTH`, `HEIGHT`, and `ISFULLSCREENMODE`.
- **Prefix registry (`system.reg` / `user.reg`):** check
  `Software\Wow6432Node\Gravity Soft\Ragnarok` (`DEVICENAME`, `GUIDDEVICE`, `GUIDDRIVER`) and
  `Software\Gravity\RagnarokOnline`. Missing device entries on a fresh prefix frequently cause an
  early hang until OpenSetup saves settings.
- **Game directory overlays:** check `.ro-launcher-dgvoodoo.json`, `DDraw.dll`, `D3DImm.dll`,
  `dgVoodoo.conf`, `dinput.dll`/`dinput.ini`, and `WebView2Loader.dll`.
- **Gepard version:** read `VS_VERSION_INFO` (`FileVersion` / `ProductVersion`) from `gepard.dll`
  and compare its SHA-256 against curated records in
  `crates/ro-launcher-app/src/tools/runtime/compatibility.rs`.

## Stage 4 — Post-Mortem Crash & Static PE Analysis

When the client writes a crash log (for example `game_crash_log.txt` from Gepard):

1. **Read the black box first:**
   - `EXE version`, `Gepard version`, `EIP`, key registers (`EAX` often holds the previous call's
     `HRESULT`, such as `0x00000000` = `S_OK`), the call stack, loaded GRFs/assets timeline, and
     loaded module base/size table.
2. **Inspect PE structure (`objdump -h` or a read-only Python `struct` script):**
   - Check `ImageBase`, `EntryPoint`, `DataDirectory` (Import, DelayImport, TLS), and every
     section's `VA`, `VirtualSize`, `RawOffset`, `RawSize`, and `Characteristics` (`R/W/X`).
   - Watch for unpacked/patched layouts (`.SCY`, `.xdiff`, zero-filled non-executable sections
     where `RawSize << VirtualSize` and `Characteristics` lacks `IMAGE_SCN_MEM_EXECUTE`
     `0x20000000`).
   - Verify whether any TLS callback or DLL unpacks that section at runtime before concluding it is
     dead memory.
3. **Map crash addresses to human names (targeted disassembly only):**
   - Disassemble only the call stack callers and the crashing function with
     `objdump -d --start-address=... --stop-address=...`.
   - Use RTTI strings (for example `.?AVCRendererDX7@@`, `.?AVCRendererDX9@@`) and vtables in
     `.rdata` to identify the exact subsystem and method (`DrawScene`, `Flip`, render-system
     dispatch).
   - Never dump or reverse the whole executable; inspect only what is required to prove the failing
     instruction and its callers.

## Stage 5 — Falsification, Reconciling Windows, and Binary Diffing

1. **One-variable A/B test:** change exactly one variable at a time (e.g., switch `RENDERSYSTEM`
   from DX7 to DX9 in OpenSetup, or test a different runner in its own isolated prefix).
2. **Reconcile apparent contradictions ("it works on Windows"):**
   - Never dismiss a user's field observation, and never abandon PE evidence without reconciling
     both.
   - Check default dispatch paths (for example `RENDERSYSTEM == 0` falling through
     `RenderSystemDefault` to DX9 on a clean Windows install while Linux OpenSetup + dgVoodoo saved
     `RENDERSYSTEM = 1`), binary hashes, and saved configs until both observations are explained
     together.
   - State a concrete, falsifiable check (e.g., *"on Windows, setting `RENDERSYSTEM = 1` on this
     exact SHA-256 should crash at the same `EIP`"*).
3. **Binary diffing when a new `.exe` is supplied:**
   - Compare file sizes, SHA-256 digests, companion `gepard.license` hashes, PE section sizes
     (especially `.xdiff`), and import tables (confirm no unexpected DLLs were added).
   - Disassemble the exact previously crashing address (and its callees/vtable siblings) to verify
     the broken jump or fault was actually replaced cleanly.

## Reporting Contract

Always structure findings into four clear buckets:

1. **Confirmed facts:** exact hashes, PIDs, log lines, config values, PE headers, and instructions
   directly observed.
2. **Strong inferences:** causal links supported by the evidence, clearly labeled as inferences.
3. **Unknowns / falsifiable checks:** what was not exercised in the current environment and the
   smallest test that would confirm or refute it.
4. **Owner of the fix:** explicitly distinguish whether the fix belongs in client settings
   (OpenSetup / DX9), server binaries, or RO-Launcher diagnostics/UX.
