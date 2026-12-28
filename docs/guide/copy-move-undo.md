<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Copy, move and undo

| To | Do this |
|---|---|
| Copy | <kbd>Ctrl</kbd>+<kbd>C</kbd>, then <kbd>Ctrl</kbd>+<kbd>V</kbd> in the other folder |
| Move | <kbd>Ctrl</kbd>+<kbd>X</kbd>, then <kbd>Ctrl</kbd>+<kbd>V</kbd>. Or drag the files |
| Rename | <kbd>F2</kbd> |
| Delete | <kbd>Delete</kbd> moves to the trash of your system |
| Make a folder | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> |
| Take it back | <kbd>Ctrl</kbd>+<kbd>Z</kbd> |

Files can go from one usrfm window to another, and to and from other programs.

A drag moves files. Hold <kbd>Ctrl</kbd> to copy them, or <kbd>Option</kbd> on a Mac. The text beside the pointer says what will happen. Drop folders on the sidebar to add them there.

### To and from other programs

Files that you copy in another file manager can be pasted in usrfm. If they were cut there, usrfm copies them and leaves the originals. On Linux it also works the other way, from usrfm to other programs.

A copied picture, such as a screenshot from Spectacle, becomes a file when you paste it. It gets the name the program suggests, or `Picture.png`.

You can drop files from other programs on usrfm. They are copied, because the other program may still need them. On Linux with Wayland, hold <kbd>Ctrl</kbd> to move them.

You can also drag files out of the usrfm window, for example into a mail, a chat or another file manager. The other program decides whether it copies or moves them. In Windows Explorer that depends on the drive, as usual: on the same one it moves, and <kbd>Ctrl</kbd> copies. On Linux this needs Wayland. On X11 it does not work yet, because the UI framework cannot do it there.

The **New** submenu of the right-click menu makes a folder, a text file, a Markdown file, or an empty document, spreadsheet or presentation in OpenDocument format.

## When a name is taken

usrfm never replaces a file without asking. It shows both files with size and date, and you choose:

- **Keep both** gives the new file another name, like `Notes (2).txt`
- **Replace** takes the new file. This cannot be undone
- **Skip** leaves everything as it is
- **Merge** is for two folders with the same name

**Same for all** uses your answer for the other files as well.

## What protects your files

- New files are written under a temporary name and get their real name when they are complete. A stopped copy leaves no half files.
- When files go to another disk, usrfm checks the copies before it removes the originals.
- Links are copied as links. usrfm does not follow them.
- usrfm refuses to move your home folder, or a folder that contains it.

## Undo

<kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back the last step: a copy, move, rename, new file or folder, or a move to the trash. usrfm remembers 50 steps until you close it. Copies that you undo go to the trash, so they are not lost.

If you cut a file and have not pasted it, <kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back the cut.

Before it undoes something, usrfm looks whether the files are still as it left them. If you have changed one, or something else has the old name now, it says so and changes nothing. There is no redo.

Changes on a [server](servers.md) cannot be undone.
