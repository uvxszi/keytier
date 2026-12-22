<div align="center">

<img src="assets/keytier.png" width="96" alt="">

# Keytier

**A small, fast replacement for the Razer app, with light sync for your other RGB gear too.**

[![CI](https://github.com/uvxszi/keytier/actions/workflows/ci.yml/badge.svg)](https://github.com/uvxszi/keytier/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/uvxszi/keytier)](https://github.com/uvxszi/keytier/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

[**Download**](https://github.com/uvxszi/keytier/releases/latest) · [Devices](docs/DEVICES.md) · [How it works](docs/HOW-IT-WORKS.md) · [Contributing](CONTRIBUTING.md)

<img src="assets/screenshots/home.png" width="860" alt="Home page with every connected device drawn in its own lighting">

</div>

One exe. No account, no services, no admin rights. Settings are written to the device's **onboard memory**, so they keep working with Keytier closed, on any PC. It runs fine next to Razer Synapse, and takes over when Synapse crashes.

## Download

Get it from the [latest release](https://github.com/uvxszi/keytier/releases/latest). Windows 10 or 11, 64-bit.

| File | For |
|---|---|
| `Keytier-x.y.z.msi` | Installer with a Start menu entry |
| `Keytier-x.y.z-portable.zip` | Unzip and run. Keeps its settings in its own folder |
| `Keytier-x.y.z.exe` | Just the program |

The files aren't code-signed, so Windows SmartScreen may ask the first time: *More info*, then *Run anyway*. `SHA256SUMS.txt` lists their checksums.

No Razer device at hand? `Keytier.exe --demo` shows the app with simulated ones.

## What it does

| | |
|---|---|
| **Mice** | DPI stages with separate X/Y, button remapping (keys, shortcuts, media, turbo, DPI, profiles), polling rate, scroll wheel modes, lift-off distance |
| **Keyboards** | Key remapping. On analog boards also the Fn layer, actuation point and rapid trigger per key, and Snap Tap |
| **Lighting** | Stored effects per zone and per onboard profile, with a live preview |
| **Profiles** | Add, copy, rename, delete and switch onboard profiles |
| **Wireless** | Battery level and sleep timer |
| **Everywhere** | Undo (Ctrl+Z), automatic backups, factory reset, full keyboard control (F1 lists the shortcuts) |

You only see settings your device actually answers for.

<img src="assets/screenshots/mouse-buttons.png" width="430" alt="Button remapping"> <img src="assets/screenshots/actuation.png" width="430" alt="Actuation per key">
<img src="assets/screenshots/keyboard-lighting.png" width="430" alt="Keyboard lighting"> <img src="assets/screenshots/sync.png" width="430" alt="Light sync">

### Light sync

One effect flowing across all your lights: solid, gradient, breathing, spectrum, wave, aurora, ember, starlight, or off. Each device can follow the effect, stay dark or keep its own lighting. It is drawn live and never overwrites the lighting stored on your Razer devices.

- **Razer** devices are driven directly.
- **Most other brands** (Corsair, Logitech, ASUS, MSI, SteelSeries, memory, graphics cards and more) work through [OpenRGB](https://openrgb.org). Start its SDK server and they show up.
- **Windows Dynamic Lighting** devices (HID LampArray) work directly.
- **Gigabyte** motherboards with RGB Fusion 2 work directly.

## Supported devices

Keytier knows [310 Razer USB ids](docs/DEVICES.md): mice, keyboards, laptops, keypads, mouse mats, headsets, speakers, light strips, docks. Newer devices are asked what they can do when you plug them in.

How well each one is tested:

| | |
|---|---|
| **Checked on the real device** | Basilisk V3, Huntsman V3 Pro |
| **Not checked on hardware yet** | All other Razer devices. Built from public protocol documentation and tested against simulated ones. The app labels them |
| **Light sync** | Checked on the two devices above. Other brands: tested against a mock OpenRGB server, not yet on real hardware |

If you have one of them, a [short report](https://github.com/uvxszi/keytier/issues/new?template=device.yml) helps a lot. Bluetooth isn't supported; use the cable or the USB receiver.

**Not included:** macros, Chroma Studio, per-game profiles and app launching. Macros already stored on a device are kept.

## Next to Synapse

While Synapse runs, it puts devices in a mode where Synapse itself handles input and lighting. If it crashes, they can stay stuck like that until you replug them. Keytier's **guardian**, a tiny background process, notices and hands the devices back to their onboard settings within a second. You can turn it off in Settings. [More on how that works](docs/HOW-IT-WORKS.md#the-guardian).

## Locked yourself out with a key binding?

Press Ctrl+Z in Keytier, switch profile with the button on the device, or press Win+R and run `"<path to>\Keytier.exe" --reset-bindings`. All commands:

```
Keytier.exe --demo             try it with simulated devices
Keytier.exe --reset-bindings   reset every remapped key and button
Keytier.exe --reset-all        reset bindings, actuation, DPI and lighting
Keytier.exe --onboard          hand the devices back to their onboard profiles
Keytier.exe --stop             stop the guardian until Keytier is opened again
Keytier.exe --uninstall        remove autostart, watchdog and shortcuts
```

## Build it yourself

With stable [Rust](https://rustup.rs) on Windows:

```
cargo build --release
cargo test
```

[CONTRIBUTING](CONTRIBUTING.md) has the code map and how releases are made.

## Credits

The facts about device ids, transaction ids and lighting matrices come from the [OpenRazer](https://openrazer.github.io) and [OpenRGB](https://openrgb.org) projects; no code was taken from either. The window is built with [egui](https://github.com/emilk/egui).

Not affiliated with or endorsed by Razer Inc. Razer, Synapse, Chroma and the device names are trademarks of Razer Inc. [MIT license](LICENSE).
