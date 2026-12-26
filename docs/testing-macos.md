<!-- SPDX-FileCopyrightText: 2026 Arne K. -->
<!-- SPDX-License-Identifier: EUPL-1.2 -->

# Testing usrfm on a Mac

usrfm has never run on macOS. This is how to build and start it, and what to look at.

## Build it from source

You need macOS 12 or newer and about 10 GB of free space.

1. **Install Xcode** from the App Store and open it once, so that it can finish its setup. The Xcode command line tools alone are not enough: GPUI compiles its Metal shaders during the build, and the compiler for that is only in the full Xcode.
2. **Select it**, in case the command line tools were there before, and check that the shader compiler is there:

   ```sh
   sudo xcode-select --switch /Applications/Xcode.app
   xcrun metal --version
   ```

   Xcode 26 and newer download it separately. If the last command reports that it is missing, run `xcodebuild -downloadComponent MetalToolchain`.
3. **Install Rust** from [rustup.rs](https://rustup.rs).
4. **Build and start usrfm:**

   ```sh
   git clone https://github.com/usrutils/usrfm
   cd usrfm
   cargo run
   ```

   The first build takes a while. Use `cargo run --release` to judge the speed.

A real app, with an icon and its own place in the Dock:

```sh
cargo build --release
packaging/macos/app.sh target/release/usrfm target/usrfm.app
open target/usrfm.app
```

Please test the app too, and not only `cargo run`. macOS treats a program from a terminal differently: it gets the permissions and the `PATH` of the terminal.

## Open a downloaded app

The app from a release is not signed by a developer that Apple knows, so macOS blocks the first start.

1. Unpack `usrfm-…-macos-aarch64.app.zip` (Apple processor) or `usrfm-…-macos-x86_64.app.zip` (Intel), and move usrfm to Applications.
2. Open it. macOS says that it cannot check it. Click **Done**, not "Move to Trash".
3. Open **System Settings > Privacy & Security**, scroll down to the message about usrfm, and click **Open Anyway**.

Or remove the mark that the browser has put on the download:

```sh
xattr -dr com.apple.quarantine /Applications/usrfm.app
```

An app that you built yourself, or that `install.sh` installed, does not have this mark.

## What to look at

Use a folder with copies, not your real files. "Known" means that the source already shows a gap, so please only confirm it.

**Start and window**

- [ ] usrfm starts, and the icon in the Dock and in Finder is sharp
- [ ] The red, yellow and green buttons work and do not cover anything in the top bar
- [ ] Full screen works and can be left again. Known: the room for the three buttons stays empty there
- [ ] The window can be moved by its top bar, and a double click on it zooms
- [ ] Closing the last window ends usrfm
- [ ] Known: there is no menu bar for usrfm, so <kbd>Cmd</kbd>+<kbd>Q</kbd>, <kbd>Cmd</kbd>+<kbd>W</kbd>, <kbd>Cmd</kbd>+<kbd>H</kbd> and <kbd>Cmd</kbd>+<kbd>M</kbd> probably do nothing
- [ ] Known: a folder dropped on the Dock icon does not open

**Look**

- [ ] Text is sharp and not too thin or too bold, on a Retina screen and on a normal one
- [ ] Icons are sharp, also after moving the window to another screen
- [ ] Dark and light mode follow the system while usrfm is open
- [ ] Names with umlauts, Japanese characters and emoji look right

**Keys** (settings > keymap, once with the usrfm preset and once with macOS)

- [ ] <kbd>Cmd</kbd> takes the place of <kbd>Ctrl</kbd> everywhere, and the settings show the right keys
- [ ] <kbd>Cmd</kbd>+<kbd>C</kbd>, <kbd>X</kbd>, <kbd>V</kbd> and <kbd>A</kbd> work in the file list and in text fields
- [ ] <kbd>Cmd</kbd>+<kbd>Backspace</kbd> moves to the trash, and <kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>.</kbd> shows hidden files
- [ ] <kbd>Space</kbd> shows the preview, and with the macOS preset <kbd>Enter</kbd> renames

**Files**

- [ ] A double click opens a file with its app
- [ ] "Open with" lists the apps and opens the right one. Known: apps in folders, like Terminal in Utilities, are missing
- [ ] Known: a double click on an app, such as `/Applications/Safari.app`, opens it as a folder
- [ ] macOS asks for access to Desktop, Documents and Downloads. After "Don't Allow", usrfm explains why the folder is empty
- [ ] Copy, move, rename and new folder work, and undo takes them back
- [ ] Known: a copied file loses its Finder tags and other extended attributes. The same happens when a file is moved to another disk
- [ ] The trash works, and the files appear in the trash of Finder
- [ ] Known: undo cannot bring files back from the trash. It should say so clearly. Look if Finder offers "Put Back" for them

**Together with Finder**

- [ ] Files copied in Finder can be pasted in usrfm
- [ ] Known: files copied in usrfm cannot be pasted in Finder, because usrfm only writes text
- [ ] Dragging files works in both directions

**Disks**

- [ ] The start disk appears once, with its name and the right free space
- [ ] A USB stick and an opened `.dmg` appear in the sidebar and go away again
- [ ] There are no system volumes like Preboot or VM

**Everything else**

- [ ] The password store: if this version can save passwords for servers, they appear in the app Keychain Access, and usrfm finds them after a restart. macOS may ask again after every new build, because the ad hoc signature changes
- [ ] Magic Wormhole sends a file to another computer and receives one. macOS may ask about incoming connections
- [ ] "Open in terminal" opens Terminal in the right folder. It is always Terminal, also when you use iTerm
- [ ] Git status, plugins and rar archives work in the real app. Known risk: an app started from Finder does not find programs from Homebrew, because its `PATH` has only the folders of the system
- [ ] Thumbnails, archives and search work in a large folder
- [ ] `usrfm --paths` shows folders in `~/Library`, and settings are still there after a restart
- [ ] Settings > About shows the system and the graphics card, and opens the folder for crash reports

## Report a problem

Copy the details from **Settings > About**. If usrfm crashed, add the newest file from its `crashes` folder. If there is none, look in the app Console under **Crash Reports** for usrfm. Started from a terminal, usrfm also prints its errors there.
