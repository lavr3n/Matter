# Matter

[Download Matter for Windows](https://github.com/lavr3n/Matter/releases/latest/download/Matter-Launcher.exe) · [Website](https://matter-rust.pages.dev)

A Rust launcher and unofficial client with GPU simulation for water, lava and slime.

![Matter launcher](screens/launcher.png)

![Water](screens/water.webp)

| Lava | Slime |
| --- | --- |
| ![Lava](screens/lava.webp) | ![Slime](screens/slime.webp) |

## Getting started

1. Save Matter-Launcher.exe to a writable folder on the drive you want to use and open it. Set MATTER_HOME to an absolute path to choose the data folder.
2. Matter imports your Minecraft Java Edition 26.4.1 installation if it finds one. Set HORIZON_MINECRAFT_DIR for a custom location. If the resources are missing, click **Download Minecraft**. This option uses a verified copy of the upstream [Horizon launcher](https://github.com/horizon-rust/horizon/releases/tag/launcher%400.2.110) for Microsoft sign-in and requires an account that owns Java Edition. Only enter the displayed code on Microsoft's site.
3. Watch the console while Matter fetches and verifies files from Mojang. You can cancel during the transfer. Retrying reuses completed files. Once ready, select a world or click **Play**.

## Fluids in this preview

Water and lava taps now follow simulation time. Only source blocks feed a stream. Where the two density fields overlap, lava develops a dark crust and steam rises above the water. Ripples and warm reflections follow the contact zone. Heated water carries bubbles into the flow. Surface reconstruction stretches fast jets along their velocity. Reflections trace the visible depth buffer and fall back to sky shading outside the frame. The particle pool reserves space for placed slime. Changes to the particle limit rebuild active sources. The particle simulation is local and bounded. Vanilla block rules still determine world state. Fabric mods are not required or bundled.

English is the default. Use **Settings → Game → Launcher language** to switch to Russian. Game language is a separate option. Find graphics presets under Settings → Performance.

Preview build. First launch on a clean PC has not been tested. Shader packs are separate. No Mojang game files or player saves are bundled.

## Build from PowerShell

Requires Rust MSVC, Visual Studio build tools, Git and Python 3.11+. Prepare resources from your own game following Horizon instructions or put the release facts.zip into bundle.
~~~powershell
git clone https://github.com/horizon-rust/horizon.git horizon
git -C horizon checkout c2fa48c53ba54f2202b08cdba0fbcaf7ced29711
git -C horizon apply ../matter.patch
Copy-Item additions/crates horizon/ -Recurse -Force
$env:CARGO_TARGET_DIR = "$pwd/target"
Push-Location horizon
cargo build --profile fast -p horizon-game -p horizon-prepare
Pop-Location
python pack.py
if (!(Test-Path bundle/facts.zip)) {
  target/fast/horizon-prepare.exe pack-facts --resources horizon/.local/horizon-client/26.4.1 --out bundle/facts.zip
}
cargo build --release --manifest-path matter-launcher/Cargo.toml
Copy-Item target/release/matter-launcher.exe Matter-Launcher.exe
~~~

## Source and licensing

Based on [Horizon](https://github.com/horizon-rust/horizon/tree/c2fa48c53ba54f2202b08cdba0fbcaf7ced29711). Rendering, world and settings changes are in matter.patch and additions. See matter-gpu for the solver and matter-launcher and pack.py for the launcher and packaging. LGPL-3.0-or-later. See LICENSE, LICENSES, THIRD_PARTY_NOTICES.md and matter-launcher/NOTICE.md.

Unaffiliated with Mojang, Microsoft and the Horizon team.