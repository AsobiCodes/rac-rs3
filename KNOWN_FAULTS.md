# Known issues in 0.6.3

## Startup and performance

- The first launch after an update or driver change can take several minutes. On PCs with 16 GB of RAM or less, some AMD drivers can run out of memory and cause the game to close. The Radeon RX 9000 shader change is unverified on hardware. If startup fails, please share `player\log.txt`.
- Restart the game after enabling DLSS frame generation.
- Frame rates vary by level. Try a lower preset or turn off individual effects. You may still notice pauses at the start of cutscenes or when many characters appear.

## During play

- Save before opening a vendor. A player reported two freezes on an earlier build. We couldn't reproduce them.
- Some pillars on Marcadia disappear as you turn. Some Florana leaves look pale. On one desert planet, sand can look like straw and some coral floats.
- In free camera mode, press P to pause. The PS2 view then hides health and weapons. With Arsenal Mastery on, that view doesn't follow the paused camera.
- Older quick saves can show outdated key names. Even with swapped buttons, the shop shows Cross for Buy and Yes.
- Infinite health doesn't protect against falls or lava.
- One story screen uses Sasha's PS2 model. Modern 1.0 and 2.0 use the PS2 health and weapon display.
- A log message saying a hook is missing from the game library is harmless if followed by "interpreted".

## Untested

- Intel graphics, FSR, multiple monitors and physical controllers and their button icons.
- New controls for vehicles, turrets, the ship, vendors and weapon switching in combat.
- French, German, Spanish and Italian.
- A full Arsenal Mastery playthrough. Back up `player` before enabling it and keep an older quick save.
- Hard drive installation and power loss during compression.

## Unsupported

US and Japanese discs, Linux, HDR and cards without Vulkan ray tracing. The game uses Vulkan even if you select DirectX 12 in launcher 0.2.2.
