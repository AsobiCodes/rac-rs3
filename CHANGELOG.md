# Changelog

## v0.6.4

Updating from 0.6.3? Back up your player folder, then update the game in the RAC-RS Launcher. Under **Packs**, choose **Look again** and check **Characters** for the new models. The game includes Arsenal Mastery 1.1.9 as an optional mod.

### Bug Fixes

- **Split view** — F4 now hides the text at the top and bottom of the screen, even when the action is frozen. The divider stays visible.
- **Starship Phoenix** — The briefing screen now shows all seven slides during Sasha’s presentation instead of going blank.
- **Plasma Whip** — Enhanced mode no longer draws the angular PS2 trail underneath the red or blue arc. Original mode keeps the PS2 effect.
- **Lightsaber** — The PC Options shortcut no longer interrupts the cheat code in the pause menu. Press **Circle, Square, Circle, Square, Up, Down, Left, Left**.
- **Arsenal Mastery** — You can now switch between weapon and Ratchet upgrades with **Q/E** or **L1/R1** from the pause menu and the vendor.
- **Modern 3 HUD** — With a Nano-Pak equipped, the health panel now stays visible and the EXP label stays with its bar instead of appearing in the middle of the screen.

### Characters and menus

- Ratchet has a new head and tail with individual strands of fur for his first four outfits. Big Al has a new model for his lab appearance, and both versions of Courtney Gears have been updated.
- Ratchet turns his head and shifts his stance in the main menu and on the pause screen. Pause shows the armour he’s wearing in the game.
- Changed weapon positioning in the Weapons menu. Large previews at the vendor and in Arsenal Mastery use the new positioning too.
- When you start a new game in an occupied slot, the warning shows the slot number. It waits for you to release the button and pauses briefly before accepting a new confirmation. You can cancel immediately.

### In the game

- In Enhanced mode, the Plasma Whip and the light it casts are red at levels 1 and 2. They turn blue at level 3.
- In split view, the PS2 and RAC-RS labels sit above the free camera controls.

### Performance and graphics

- The game prepares weapons from the first Quick Select wheel in the background. The renderer reuses unchanged textures and model data when drawing the next frame.
- Automatic video memory management accounts for both the screen resolution and the game's internal rendering resolution. It reserves space for loading models and weapons together. On cards with limited VRAM, moving character data can use a smaller temporary buffer.
- DLSS Auto chooses a model based on your RTX generation and quality setting. You can still select a model manually.

### Arsenal Mastery 1.1.9

- **Limit weapon XP per enemy** is on by default in this optional mod. Each regular enemy can award up to 10% of a weapon level and a boss up to one level, including bonuses. This also applies in Challenge Mode. Smaller awards stay the same.
- When one blast defeats several enemies, the limit applies separately to each enemy the game identifies. The progress bar keeps fractional XP.
- From the pause screen or vendor, press **U** or **R3** for a weapon’s upgrade grid. Press **H** or **L3** for Ratchet.
