# Known faults in 0.6.2

## Seen
- **The game can stop responding when you open a vendor.** A player saw it twice on an earlier build. We could not make it happen again. Save before you use a vendor.
- **The frame rate differs a lot between levels.** Some are much slower than others. Lower the preset or switch single effects off if a level is too slow.
- **The first start after an update or a new graphics driver can take many minutes**, while the graphics are prepared.
- Old quick saves can show old key names in some hints.
- On one desert planet, parts of the ground look like straw instead of sand, and a few corals float a little above the ground.
- Some leaves on Florana are paler than they should be.
- Infinite health does not help against falls and lava.
- On one story screen, Sasha shows as the old PS2 model.
- The Modern 1.0 and 2.0 menus still show the PS2 health and weapon display. Only Modern 3.0 has its own.
- With the button swap switched on, the shop still shows Cross for Buy and Yes.
- In the log, "FAULT hook ... is not in the game library" is harmless when "interpreted" follows.

## Not tested yet
- AMD and Intel graphics cards.
- Controllers: the new button symbols have not been checked with a real controller.
- Arsenal Mastery: it has not been played through. Copy the folder `player` before you switch it on. If you switch it off again, keep an older quick save.
- Vehicles, turrets, the ship and vendor keys, and changing weapons during a fight with the new controls.
- French, German, Spanish and Italian.
- FSR, frame generation and more than one monitor.
- Installing on a hard disk (not an SSD).
- A power cut while the installed files are being made smaller. We only tried it by ending the program.

## Does not work
- USA and Japanese discs.
- Linux.
- Graphics cards without Vulkan ray tracing.
- DirectX 12 has no ray tracing and is untested.
- HDR.
