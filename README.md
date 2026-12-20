# Matter

[Download Matter for Windows](https://github.com/lavr3n/Matter/releases/latest/download/Matter-Launcher.exe) · [Website](https://matter-rust.pages.dev)

A Rust launcher and unofficial client with GPU simulation for water, lava and slime.

![Matter launcher](screens/launcher.png)

![Water](screens/water.webp)

| Lava | Slime |
| --- | --- |
| ![Lava](screens/lava.webp) | ![Slime](screens/slime.webp) |

## Getting started

1. Run your copy of Minecraft Java Edition 26.4.1 once using the official launcher.
2. Save Matter-Launcher.exe to a writable folder and open it. The client extracts and imports your local game resources. For a custom installation set HORIZON_MINECRAFT_DIR.
3. Select a world and click Play. Set MATTER_HOME to an absolute path to choose your data folder.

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