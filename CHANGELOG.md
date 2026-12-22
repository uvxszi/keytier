# Changelog

## 1.1.1 (2026-12-22)

- Fixed: the Basilisk V3 offered Breathing on its Lighting tab, which the mouse can't store. Light sync has a Breathing effect that works on it.
- Light sync and Off are now checked on a real Basilisk V3 and Huntsman V3 Pro.

## 1.1.0 (2026-12-22)

- **Off, everywhere.** Light sync has an Off effect that darkens every synced light. Each device in its list can also be set to *Sync*, *Off* or *Own* (its own lighting), whatever its brand.
- The Lighting tab always offers Off. Razer devices without an "off" of their own are set to black at the lowest brightness.
- Lights that only have one color now go dark too, both with Off and when the display is off or the PC is idle.
- A profile you made dark on purpose is no longer reported as a problem or lit up again by the brightness protection.

## 1.0.0 (2026-12-22)

First public release.

- **Every Razer device type**: 310 USB ids across mice, keyboards, laptops, keypads, mouse mats, headsets, speakers, light strips and docks. Newer devices that aren't listed describe themselves when plugged in.
- **Light sync**: one effect across all your lights, with eight effects. Drives Razer devices directly, other brands through OpenRGB or Windows Dynamic Lighting, and Gigabyte motherboards on its own.
- **New window**: a home page with your devices drawn in their real colors, live lighting previews, a clickable mouse and keyboard, accent colors and size.
- Battery level and sleep timer for wireless devices.
- Only settings the device answers for are shown. Models nobody has checked yet are labelled.
- Installer, portable and single-exe downloads. Opening a new version replaces the old background guardian.
- Demo mode (`Keytier.exe --demo`) with simulated devices.
- Fixed: "Reset everything on this profile" left the polling rate as it was.
