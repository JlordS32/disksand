# Disk sand: a disk space analyzer made of falling sand

Disk sand is a free, open source disk space analyzer for Windows. It shows what is taking up space on your PC as falling sand: a folder pours in, and bigger things make bigger piles. Then pick fire, acid, dynamite, a black hole or a sandworm, and destroy what you don't need. It goes to the Recycle Bin, and undo brings it back.

![Disk sand showing a folder as piles of coloured sand, while a sandworm eats a blue pile](docs/worm.png)

## Get it

[Download the latest version](https://github.com/JlordS32/disksand/releases/latest) for Windows 10 or 11, unzip it and open `disksand.exe`. There is nothing to install.

Windows may warn you about an unknown publisher, because the app isn't signed. Choose **More info**, then **Run anyway**. The release is built by GitHub from the code in this repo.

## Use it

It starts with your Downloads folder. Choose another folder with the button at the top, or drop one on the window.

| To do this | Do this |
| --- | --- |
| Look inside a folder | Double-click its pile. Backspace goes back |
| Destroy a pile | Pick a tool, then hold the mouse on the pile for about a second |
| Undo | Ctrl+Z, as many times as you like while the app is open |
| Find the biggest files, or likely junk | The buttons at the top, or Tab |
| Colour by kind or by age | C |
| Push the sand | Drag with the right mouse button, press Space, or shake the window |
| Open it in its folder, or copy its path | Right-click the pile |
| Hide the names, then save a picture | H, then P |
| Count again | F5 |

F1 shows the help and your badges.

## How it keeps your files safe

- Nothing is ever deleted for good. Things move to the Recycle Bin, and if the bin can't take something, it stays where it is.
- No tool is picked when the app opens. A pile is only destroyed if you press on it and keep holding on that same pile.
- It asks first for anything of 1 GB or more, anything with 200 or more files, and anything with pictures or documents in it.
- It counts a pile again just before moving it. If anything changed since you saw it, it stays.
- It refuses Windows, Program Files, app data, your home folder and the main folders in it, such as Documents and Pictures. It also refuses itself.
- It doesn't follow links. OneDrive files that are only in the cloud count as zero.

![Disk sand asking before it destroys a 5 GB file](docs/asks-first.png)

You get the space back when you empty the Recycle Bin yourself. Disk sand never empties it.

The Junk view lists old installers in Downloads, unfinished downloads, crash dumps, and folders that developer tools can make again, such as `node_modules`. It is a guess, so look before you destroy.

It makes no network connections. Its settings and badges are in `%APPDATA%\Disk sand`.

## Build it

You need [Rust](https://rustup.rs).

    cargo test --release
    cargo build --release

It is made for Windows. It also builds and runs on Linux, where things go to the Trash. Install the ALSA headers first (`libasound2-dev` on Ubuntu).

## Licence

The code is MIT. The font is Fredoka under the SIL Open Font License, see `assets/FONT-LICENSE.txt`. The packages it uses are listed in `THIRD-PARTY-LICENSES.txt`.
