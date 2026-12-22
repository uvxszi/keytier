# Contributing

## Got a Razer device? Tell us how it went

Only the Basilisk V3 and Huntsman V3 Pro have been checked on real hardware. A report from any other device helps, even "everything works". Open a [device report](https://github.com/uvxszi/keytier/issues/new?template=device.yml) with the output of:

```
cargo run --release --example probe
```

It only reads, and changes nothing. Remove serial numbers before posting.

Once each setting is confirmed on a model, its entry can move to `MODELS` in `src/models.rs` with `tested: true`.

## Building

You need Windows and stable [Rust](https://rustup.rs).

```
cargo run -- --demo                  # try the window with simulated devices
cargo test                           # no hardware needed
cargo clippy --all-targets
cargo run --release --example screenshots   # retake the README pictures
```

These write to the devices that are plugged in (Basilisk V3 and Huntsman V3 Pro only) and put everything back afterwards. Close Synapse first:

```
cargo run --release --example selftest
cargo run --release --example profiletest
cargo run --release --example lighttest
```

`KEYTIER_FAKE_SYNAPSE=dead` (or `hung`) makes the guardian believe Synapse is gone, to test the takeover without killing it.

## Where things are

| | |
|---|---|
| `src/proto.rs` | Wire format, bus lock |
| `src/device.rs` | Reading and writing settings, undo, factory reset, backups |
| `src/models.rs`, `src/catalog.rs` | Devices, key layouts |
| `src/finder.rs` | Finds the right USB interface, asks unknown devices what they can do |
| `src/sim.rs` | Simulated firmware for demo mode and tests |
| `src/sync/` | Light sync: effects and the Razer, OpenRGB, LampArray and Gigabyte drivers |
| `src/worker.rs`, `src/system.rs` | USB thread, guardian, Synapse watch, Windows integration |
| `src/app/`, `src/ui/` | The window |

## Releasing

Set the version in `Cargo.toml`, add a section to `CHANGELOG.md`, then push a tag:

```
git tag v1.2.3
git push origin v1.2.3
```

GitHub Actions tests, builds the exe, zip and MSI, installs and removes the MSI once, and publishes the release.
