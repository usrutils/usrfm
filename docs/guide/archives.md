<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Archives

usrfm extracts these formats:

| Format | Files |
|---|---|
| zip | `.zip` |
| 7z | `.7z` |
| rar | `.rar`, if 7-Zip or unrar is installed |
| tar | `.tar`, `.tar.gz`, `.tar.xz`, `.tar.zst`, `.tar.bz2` and short forms such as `.tgz` |
| Single packed files | `.gz`, `.xz`, `.zst`, `.bz2` |

It makes zip, 7z, tar.gz, tar.xz and tar.zst.

## Extract

Right click an archive and choose from **Extract**:

- **Extract here** puts the content into the open folder
- **Extract to Photos/** makes a folder with the name of the archive
- **Extract to…** lets you choose the folder

If the archive has a password, usrfm asks for it. If a name is taken, you choose between keeping both, replacing and skipping.

## Compress

Select files, right click, and choose **Compress…**.

<!-- picture: part-compress | The dialog for a new archive, with name, folder, five formats and the button Compress. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../../assets/img/part-compress-dark-472.jxl 472w, ../../assets/img/part-compress-dark-944.jxl 944w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/part-compress-dark-472.avif 472w, ../../assets/img/part-compress-dark-944.avif 944w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/part-compress-dark-472.webp 472w, ../../assets/img/part-compress-dark-944.webp 944w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/part-compress-dark-472.png" alt="The dialog for a new archive, with name, folder, five formats and the button Compress." width="472" height="506" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../../assets/img/part-compress-light-472.jxl 472w, ../../assets/img/part-compress-light-944.jxl 944w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../../assets/img/part-compress-light-472.avif 472w, ../../assets/img/part-compress-light-944.avif 944w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../../assets/img/part-compress-light-472.webp 472w, ../../assets/img/part-compress-light-944.webp 944w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../../assets/img/part-compress-light-472.png" alt="The dialog for a new archive, with name, folder, five formats and the button Compress." width="472" height="506" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

| Format | Good for |
|---|---|
| zip | Sharing. Opens on every computer and phone |
| 7z | Small files. Many computers need an extra program for it |
| tar.gz | Linux and macOS. Keeps permissions and links |
| tar.xz | Very small, but slow to make |
| tar.zst | Backups and newer Linux systems. Fast and still small |

The settings below the format:

| Setting | Formats | |
|---|---|---|
| Level | All | Five steps from Fastest to Smallest |
| Password | zip, 7z | Encrypts with AES-256. usrfm cannot open the archive without it either |
| Hide file names | 7z | The list of files needs the password too |
| Dictionary | 7z, tar.xz, tar.zst | 4, 16, 64 or 128 MB. A larger one makes large archives smaller and needs more memory, also to extract them |
| Solid blocks | 7z | How many files are packed together. Off, 16 MB, 256 MB, 4 GB or all |

## Archives from the internet

usrfm does not trust what is in an archive. Names cannot lead out of the folder you extract to, and links are only made if they stay inside it. Everything goes into a hidden folder first and moves to its place when it is complete. usrfm asks before it extracts something that is absurdly large for the size of the archive.

You can switch all of this off with **Archives** in **Settings > Plugins**.
