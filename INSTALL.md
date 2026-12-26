# Install guide

No programming knowledge is needed.

## Before you start

You need a disc image (an `.iso` file) of **your own** European Ratchet & Clank 3 disc, serial SCES-52456.
The serial is printed on the disc and on the box. A disc image is a copy of the whole disc in one file.
You make it with a DVD drive and a disc imaging program.

Free disk space: about 137 GB while it installs. The finished game takes about 54 GB. The launcher shows the exact number before you install.
The download is about 30 GB.

## Why your disc is needed

The downloads contain our own models, light and redrawn or reworked textures. The program code, sound, music and films of the game are not included: they come from your own disc.
The packs were made with the original game as the model, so some of their data (shapes, places of objects, reworked pictures) is derived from it. They are locked and open only with your own European disc.
The game belongs to its owners, so we may not give it to you.
The launcher only reads your disc image. Nothing is uploaded.

## Install

1. Download the [RAC-RS Launcher](https://github.com/AsobiCodes/rac-rs-launcher/releases/latest), version 0.2.2 or later, and start it.
2. Choose **Ratchet & Clank 3**.
3. Drop your disc image on the window, or click the large field to choose it.
4. Click **Install**.

If your PC lacks Microsoft's C++ runtime, the launcher says: "DLSS, FSR and frame generation need a small package from Microsoft."
**Install it** downloads it from Microsoft; Windows asks once for permission. With **Skip** the game runs without these options.
You find the same line later on the Settings page.

The launcher proposes the drive with the most free space. The line "Installs to ..." shows the folder. **Change** lets you pick another one.
The levels, their light and the textures are always installed. The new models and characters are switched on already. You can untick them under **Change**.

## What happens then

These run side by side, with one progress bar:

- The disc is checked.
- The game is made from your disc.
- The level data is made.
- The graphics are prepared for your card.
- The levels, textures and models are downloaded and unpacked.

Last, the installed files are made smaller, without any loss. The game is finished before that, so you can play at any time: the launcher waits while you play and goes on later.

With all four packs already unpacked, setup on our test PC took about 15 minutes, including the final file compression. Allow extra time for downloading, unpacking and preparing graphics on your PC.
The time depends on your PC and your internet connection. The launcher shows the time left once it has measured your PC.
You can keep using your PC. Leave the launcher open until the install is done.

## Play

The **Play** button lights up when the title and the first level are ready. The rest finishes while you play.
If you reach a level that is not ready, the game shows a loading page with the progress.
The new textures and models show once their download is done.

If an update was cut off (power cut, PC switched off), the launcher finishes it when you press **Play**. This takes a few seconds
and needs your disc image.

## Stop and go on later

Click **Stop**, or close the launcher. To go on, open the launcher and click **Continue**. Your choices are kept and it goes on where it stopped. It asks for the disc image again only if the file is no longer there.

## If something goes wrong

You get one sentence and two buttons: **Try again** and **Copy report**.
Paste the report into a [new issue](https://github.com/AsobiCodes/rac-rs3/issues).

## Remove the packs or the game

The models and characters packs have a Remove button on the Packs page.
To remove the game, take it off the list in the launcher and delete its folder.
Your saves are in the folder `player` inside it. Copy that first if you want to keep them.
