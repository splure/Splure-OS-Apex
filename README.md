# Splure OS Apex

Windows toolkit for Splure OS, written in Rust (eframe/egui). It combines tweaks, an
installer and an ISO builder, so Splure OS can be set up
without AME Wizard.

| Page | What it does |
|---|---|
| Home, Tweaks, Debloat, Customize, Apps, Maintenance | Switchable tweaks that show what is applied, presets, undo, winget app installs, restore points, startup apps |
| **Toolkit** | **Install playbook** (open a playbook folder, check requirements, run it), **ISO builder** (stock ISO to custom ISO with unattended setup), **Windows Update mode** (Normal / Security only / Paused) |

The tweak catalog has about 50 tweaks (`data/tweaks.json`). The build checks it, so a bad
entry fails the build instead of silently loading as nothing.

## Playbooks

A playbook is a folder with `playbook.json` (see `playbook-example/`). It lists supported
Windows builds, requirements (Administrator, DefenderRealtimeOff, Offline) and stages. Each
stage has steps of the same kind the tweak catalog uses: `registry`, `registryDelete`,
`service`, `cmd`, `powershell`. Other files in the folder are the payload. Scripts can use
`%APEX_PLAYBOOK%` (cmd) or `$env:APEX_PLAYBOOK` (PowerShell) for the folder path.

## ISO builder

Choose a stock ISO, pick the edition, set the options, then Build. It copies the ISO, keeps
one edition, optionally removes bloat apps, copies the playbook into the image
(`C:\Splure\Payload`, and runs `install.cmd` there at the end of setup if present), writes
`autounattend.xml` and makes a bootable ISO with `oscdimg`. Needs administrator rights,
the Windows ADK "Deployment Tools" and about 25 GB free. It never writes to a USB drive.

## Build

```
cargo test --workspace            # catalog check + logic tests
cargo build --release             # Windows, produces SplureOSApex.exe (needs admin to run)
```

XOS note: the Toolkit's features were inspired by XOS (CC BY-NC-ND) but use their own code.
The playbook came from an earlier Splure OS playbook that had scripts matching XOS files. Those
scripts and steps were replaced with newly written ones on 2026-12-21. Many registry settings
and a few standard Windows commands are still the same in both projects.

## Status

An ISO installation succeeded in a Windows VM on December 21, 2026. Later changes
still need testing on Windows. Back up your data and test in a VM with a snapshot
before installing on a physical PC.

## Install Splure OS (Toolkit page)

The Toolkit page has the Splure OS installer built in (no AME Wizard needed). Pick options, the app checks
the PC (admin, Defender real-time protection off, no other antivirus, no pending restart, plugged in), then
one button runs the steps. Steps that need TrustedInstaller run through a second copy of this exe started
by `MinSudo.exe`. `playbook/` holds the converted Splure OS playbook (`playbook.json` plus `Executables/`);
`tools/convert_ame.py` regenerates it from an `.apbx` (7z, extract with its password first).
`src/bundled_playbook.rs` embeds those files. Test in a VM before a real PC.
