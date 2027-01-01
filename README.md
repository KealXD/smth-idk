<div align="center">

<img src="packages/brthrhd/assets/art/emblem-normal.png" alt="Brthrhd --Reincarnated--" width="140" />

# Brthrhd --Reincarnated--

A Minecraft launcher for playing together: friends, parties and chat, cosmetics everyone can see, and mods that are
set up for you.

</div>

This is the BRTHRHD Client rebuilt on top of [OneClient](https://github.com/Polyfrost/OneLauncher). What it adds is described in
[docs/FEATURES.md](docs/FEATURES.md).

## Download

Get it from the [releases page](https://github.com/KealXD/smth-idk/releases/latest):

| | |
| --- | --- |
| Windows | the installer (`…-Setup.exe`), or the portable zip, which keeps everything in its own folder |
| Linux | the Flatpak, or the AppImage |

The launcher offers new versions by itself.

## The old version

The BRTHRHD Client (the one based on FreesmLauncher) can still be used. **Settings → Alternate Version** starts it, or gets it
for you first if it isn't installed. Both can be installed side by side; each keeps its own instances and settings.

## Building

You need [Rust](https://rustup.rs/) 1.97 or later.

```sh
# Run it
cargo run -p oneclient_app

# Build a release
cargo build -p oneclient_app --release
```

The bundled mods are in [`mods/`](mods) with their sources, and the party server is in [`party-server/`](party-server).

## Credits and licence

- Based on [OneLauncher / OneClient](https://github.com/Polyfrost/OneLauncher) by Polyfrost and contributors. This is a
  separate project: it isn't made, supported or endorsed by Polyfrost.
- GPL-3.0, like the project it is based on: see [LICENSE](LICENSE), and [ATTRIBUTION.md](ATTRIBUTION.md) for everything
  else that is used.
- Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
