# Disk sand

See what is filling a folder. Everything in it pours in as coloured sand, and bigger things make bigger piles. Hold the mouse on a pile to burn it, which moves it to the Recycle Bin.

This is an early prototype.

## Use it

Open `disksand.exe`. It starts with your Downloads folder. Use **Choose folder** for another one, or drag a folder onto the exe file.

- Move the mouse over a pile to see its name and size.
- Hold the mouse for a second and a half to burn it. Let go early to cancel.
- Space comes back when you empty the Recycle Bin. To undo a burn, restore the item from the bin.

## What it will not do

- It never deletes anything for good. If the Recycle Bin refuses an item, the item stays where it is.
- It will not burn Windows, Program Files, app data or your home folder.
- It will not burn the grey pile, which is all the smaller things together.
- It does not follow links. OneDrive files that are only in the cloud count as zero.

## Build

    cargo test
    cargo build --release

## Licence

The code is MIT. The font is JetBrains Mono under the SIL Open Font License, see `assets/FONT-LICENSE.txt`.
