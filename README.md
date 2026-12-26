# RAC-RS 3 · Ratchet & Clank 3

An unofficial PC port of Ratchet & Clank 3 (Up Your Arsenal) with ray traced light. Free and open source.

You need your own PS2 disc.

The downloads contain our own models, light and redrawn or reworked textures. The program code, sound, music and films of the game are not included: they come from your own disc.
The packs were made with the original game as the model, so some of their data (shapes, places of objects, reworked pictures) is derived from it. They are locked and open only with your own European disc.

This project is not affiliated with or endorsed by Sony Interactive Entertainment or Insomniac Games.
Ratchet & Clank is their trademark.

## What you need

- An ISO made from your own **European (PAL) disc, SCES-52456**. Other discs do not work.
- Windows 10 or 11, 64-bit. On "N" editions of Windows, the videos in the launcher need the Media Feature Pack.
- A graphics card with Vulkan ray tracing. Only NVIDIA cards have been tried. AMD and Intel cards are untested.
- 16 GB of memory.
- Free disk space: about 137 GB while it installs. The finished game takes about 54 GB. The launcher shows the exact number before you install.
- An internet connection for the install. The download is about 30 GB.

## Install

1. Download the [RAC-RS Launcher](https://github.com/AsobiCodes/rac-rs-launcher/releases/latest), version 0.2.2 or later.
2. Choose Ratchet & Clank 3, then your disc image.
3. Click Install.

The Play button lights up when the first level is ready. The rest finishes while you play.
At the end the launcher makes the installed files smaller, without any loss. You can play at any time.
The first start takes longer: the graphics are compiled for your card.
The [install guide](INSTALL.md) explains each step.

## Arsenal Mastery

An optional extra: weapons go on levelling up and every weapon has its own grid of upgrades. It comes with the game and is switched off.
Switch it on in the launcher under **Packs**, then start the game. Switching it off restores the original weapons and keeps your progress.
Under **Packs**, select **Check for updates** next to Arsenal Mastery to check for mod updates independently of the game.
If you switch Arsenal Mastery off, keep an older quick save.

## Settings

The launcher has all settings. The game's own menu has the main ones, under PC Options.
Is it too slow? Choose a lower preset first, then turn on DLSS or FSR. You can also switch single effects off: light, shadows, vegetation, water, sun rays, fog, clouds and more.
**Lighting: Classic** turns the new light off.

## Cheats and recording videos

All of this is off at first, in the game's menu under PC Options, Cheats.

- **Infinite health** and **Ammo Max**. Falls and lava can still end a life.
- Skips for the Qwark vid-comics, the Hacker puzzles and the Clank sections.
- **Debug mode**: Shift+F12 free camera, P freeze, PageUp and PageDown change the planet, F10 shows the original PS2 picture beside the new one, F4 hides the display.

Achievements stop while you use them.

## What is in the downloads

Our programs come ready made. The game does not. Your PC makes it from your disc.

| Download | What it is |
| --- | --- |
| The game package | Our program, our tools, setup, licences |
| Levels and light (always, about 22 GB) | Rebuilt levels and light we calculated. Many pictures are reworked originals |
| Textures (always, about 5 GB) | Redrawn and reworked textures |
| Models (optional, about 1.6 GB) | New models of weapons, gadgets and objects |
| Characters (optional, about 1.8 GB) | Rebuilt characters, enemies and suits |

The levels, textures, models and characters are locked. They open only with your own European disc.

## Please know before you start

This is the first public release.
Read the [known faults](KNOWN_FAULTS.md) first.

## Problems

[Report an issue](https://github.com/AsobiCodes/rac-rs3/issues). Say your version, graphics card, Windows version and what you did.
The launcher's Copy report button gives you the technical details. Never send disc images.

## Source and licences

This repository contains the PC port's source code under the [GPL-3.0](LICENSE).
The separate launcher is free to use and closed source starting with version 0.2.2. See the [launcher licence](https://github.com/AsobiCodes/rac-rs-launcher/blob/main/LICENSE).
Uses NVIDIA DLSS. NVIDIA RTX™ is a trademark of NVIDIA Corporation.
The NVIDIA files have their own terms. See [third-party software and credits](THIRD_PARTY.md).

The levels, textures and models in the packs are not under the GPL. They are made for use with this port only.
Rights to the original designs stay with their owners.
