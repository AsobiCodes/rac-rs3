# RAC-RS 3 · Ratchet & Clank 3

An unofficial, free and open-source PC port of Ratchet & Clank 3 (Up Your Arsenal) with ray-traced lighting.

**Updating from 0.6.2?** Use the launcher. You keep your saves and existing packs. See the [release notes](https://github.com/AsobiCodes/rac-rs3/releases/tag/v0.6.3).

You need your own European PS2 disc. The original code, sound, music and movies come from your disc. The downloads include new models, lighting and reworked textures. Some shapes, object placements and images are derived from the original game. The packs unlock only with your disc.

This project is not affiliated with or endorsed by Sony Interactive Entertainment or Insomniac Games.
Ratchet & Clank is their trademark.

## What you need

- An ISO made from your own **European (PAL) disc, SCES-52456**. Other discs do not work.
- Windows 10 or 11, 64-bit. On "N" editions of Windows, the videos in the launcher need the Media Feature Pack.
- A graphics card with Vulkan ray tracing. Tested on NVIDIA cards. The Radeon RX 9000 startup fix and Intel graphics are untested on hardware.
- 16 GB of memory.
- Free disk space: about 137 GB while it installs. The finished game takes about 54 GB. The launcher shows the exact number before you install.
- An internet connection for the install. The download is about 30 GB.

## Install

1. Download the [RAC-RS Launcher](https://github.com/AsobiCodes/rac-rs-launcher/releases/latest), version 0.2.2 or later.
2. Choose Ratchet & Clank 3, then your disc image.
3. Click Install.

Click **Play** when the first level is ready. Installation and compression continue in the background. The first launch takes longer while the game prepares shaders. See the [install guide](INSTALL.md).

## Arsenal Mastery

This optional mod adds weapon levels and upgrade grids. It is off by default. Back up `player`, enable the mod under **Packs** and start the game. Use **Check for updates** beside the mod to update it separately. Turning it off restores the original weapons and keeps mod progress. Keep an older quick save.

## Graphics

After the update, the game selects a preset once for each profile.

| Graphics memory | Starting preset |
| --- | --- |
| Under 8 GB | Low |
| 8 GB to under 12 GB | Medium |
| 12 GB to under 20 GB | High on fast cards, Medium on other cards |
| 20 GB or more | High on all cards |

For example, the 12 GB RTX 3060 starts on Medium and the 12 GB RTX 5070 starts on High.

For better performance, lower the preset in **PC Options** or try DLSS or FSR. Classic lighting turns off the new lighting. The game always uses Vulkan, even if launcher 0.2.2 shows DirectX 12.

## Cheats and recording videos

These options are off by default. Find them under **PC Options > Cheats**.

- **Infinite health** and **Ammo Max**. Falls and lava can still end a life.
- Skips for the Qwark vid-comics, the Hacker puzzles and the Clank sections.
- **Debug mode**: Shift+F12 free camera, P freeze, PageUp and PageDown change the planet, F10 shows the original PS2 picture beside the new one, F4 hides the display.

You can't earn achievements while using cheats.

## What is in the downloads

| Download | What it is |
| --- | --- |
| The game package | Our program, our tools, setup, licences |
| Levels and light (always, about 22 GB) | Rebuilt levels and light we calculated. Many pictures are reworked originals |
| Textures (always, about 5 GB) | Redrawn and reworked textures |
| Models (optional, about 1.6 GB) | New models of weapons, gadgets and objects |
| Characters (optional, about 1.8 GB) | Rebuilt characters, enemies and suits |

The levels, textures, models and characters are locked. They open only with your own European disc.

## Problems

Check the [known issues](KNOWN_FAULTS.md) first.

[Report an issue](https://github.com/AsobiCodes/rac-rs3/issues). Say your version, graphics card, Windows version and what you did.
The launcher's Copy report button gives you the technical details. Never send disc images.

## Source and licences

This repository contains the PC port's source code under the [GPL-3.0](LICENSE).
The separate launcher is free to use and closed source starting with version 0.2.2. See the [launcher licence](https://github.com/AsobiCodes/rac-rs-launcher/blob/main/LICENSE).
Uses NVIDIA DLSS. NVIDIA RTX™ is a trademark of NVIDIA Corporation.
The NVIDIA files have their own terms. See [third-party software and credits](THIRD_PARTY.md).

The levels, textures and models in the packs are not under the GPL. They are made for use with this port only.
Rights to the original designs stay with their owners.
