# Changelog

## v0.6.3

Update from 0.6.2 in the launcher. Your saves stay in place and you keep the same packs.

## Less stutter

We measured the frame rate for the slowest 1% of frames during a fight. On a PC with an RTX 5070 Ti, it rose from 36 to about 48 FPS. On an RTX 3060 laptop, we measured 11 FPS before the update and about 18–24 FPS after it. Results vary by system and scene. Work on stutter continues.

The game no longer prepares graphics programs that it does not need while you play. The first launch after the update can still take several minutes.

## Graphics settings

The game adjusts graphics once per profile after the update. It keeps your controls, sound and frame generation settings and saves your previous options in `player\pc_options.before_0.6.3.txt`.

| Graphics memory | Starting preset |
| --- | --- |
| Under 8 GB | Low |
| 8 GB to under 12 GB | Medium |
| 12 GB to under 20 GB | High on fast cards, Medium on other cards |
| 20 GB or more | High on all cards |

For example, the 12 GB RTX 3060 starts on Medium and the 12 GB RTX 5070 starts on High.

## Other changes

- Turning off ray tracing now keeps the updated ground and rock textures and improves performance.
- We changed the shaders to address a startup crash on Radeon RX 9000 cards. We haven't tested on that hardware. If the game closes while compiling shaders, please share `player\log.txt`.
- Cards with 6 GB of memory no longer reload the level shortly after startup.
- The game uses Vulkan. Launcher 0.2.2 still shows DirectX 12, but selecting it has no effect. The next launcher version hides that option.
- The menu tells you when to restart for frame generation.
- When you upgrade a weapon, only the new scene plays. Smooth and Static cameras follow double jumps.
- In free camera mode, F1 switches views and F10 shows them side by side. The PS2 view follows the paused camera with Arsenal Mastery off. Hide HUD also hides ammo and weapon levels.

See [known issues](https://github.com/AsobiCodes/rac-rs3/blob/main/KNOWN_FAULTS.md). Keep more than one save.
