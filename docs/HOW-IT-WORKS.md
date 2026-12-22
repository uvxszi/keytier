# How Keytier works

## Talking to the devices

Razer devices accept 90-byte HID feature reports: status, transaction id, size, command class, command id, 80 argument bytes and an XOR checksum. Keytier supports the lighting command families of all generations (extended, standard, classic and the Kraken headsets' own).

For a device it doesn't know well, Keytier asks each USB interface a harmless read-only question to find the one that answers. Newer firmware then lists its lighting zones and effects. A setting is only shown if reading it worked.

Keytier and its guardian take turns on the device with a named mutex, and detect collisions with Synapse by the transaction id, retrying when they happen.

## Settings live on the device

Everything except light sync, gaming mode and "switch off lighting" is stored in the device's onboard profiles, including each profile's own lighting. The device loads them by itself, on any PC.

Synapse can break lighting that should work without it, in two ways. **Lighting saved on the device** on the Lighting tab shows both and fixes them:

- *Brightness 0*: Synapse stores 0% in profiles it lights from software.
- *Software effect*: nothing shows without Synapse.

Some things worth knowing about profiles:

- Slot 1 is always there and can't be renamed or deleted. Synapse keeps a working copy of its current profile in it.
- *Factory Default* on some keyboards is Razer's failsafe. Keytier never changes it.
- Profiles made by Synapse for your Razer account may come back when Synapse runs.

## The guardian

A background process without a window or tray icon (`Keytier.exe --background`). It starts with Windows and can be turned off in Settings.

| Situation | What happens |
|---|---|
| Synapse runs normally | The guardian stands by |
| Synapse is closed, crashes or is killed | Devices go back to their onboard settings right away |
| Synapse is frozen for 8 seconds | Same. If it recovers, it takes the devices back |
| The guardian is killed | A partner process (`--sentinel`) restarts it, and the other way round |
| Everything is killed | A Task Scheduler entry (`--watchdog`) restores the devices within a minute |

It also runs gaming mode, idle lighting-off, and light sync while the window is closed.

Razer's own crash monitor can restore devices too, but Synapse only prepares it for some of them. For the models checked on real hardware, Keytier adds the missing entry.

## Light sync

Colors are sent live, about 20 times a second, with commands that don't write to the device's memory. Switching it off shows the stored lighting again. A device that Synapse is drawing is left alone.

A Gigabyte motherboard can't report what it showed before, so Keytier can't put its old colors back. Set them again in the program you used, or restart the PC.

## Files

| | |
|---|---|
| `%APPDATA%\Keytier\settings.ini`, `sync.ini` | Settings |
| `%APPDATA%\Keytier\backups` | Backups as plain text. The first one per device and profile is never overwritten |
| `%APPDATA%\Keytier\keytier.log` | What the guardian did |

The portable version keeps these in `Keytier-data` next to the exe, as long as `portable.txt` is there.

Keytier connects to nothing on the internet. Light sync connects to an OpenRGB server on this PC, if one runs.
