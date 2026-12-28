<!-- SPDX-FileCopyrightText: 2026 Arne K. -->
<!-- SPDX-License-Identifier: EUPL-1.2 -->

# Making a release

GitHub builds the files and puts them into a draft. Everything after that is done by hand. [versions.md](versions.md) explains the version numbers.

The examples use 13.1-rwx.

## Once, before the first release

- Make the repository public. The links in the packages and install scripts do not work while it is private.
- When the AUR takes new accounts again (closed on 28 December 2026): make an account on [aur.archlinux.org](https://aur.archlinux.org) and add an SSH key to it. Check that the names `usrfm`, `usrfm-bin` and `usrfm-git` are free.
- Start the Check workflow once by hand (Actions > Check > Run workflow), and see if macOS and Windows build.

## Every release

1. **Set the version.** Write `13.1.0-rwx` as `version` in `Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, commit both and push. `tools/release-version` prints the result.
2. **Wait for the Check workflow** to pass on that commit. While the repository is private, a push does not start it: use Actions > Check > Run workflow.
3. **Tag it.** The tag is the version, without a v:

   ```sh
   git tag 13.1-rwx
   git push origin 13.1-rwx
   ```

   The message of that commit must not contain `[skip ci]`, because GitHub then skips the tag too. If it does, start it by hand: `gh workflow run release.yml --ref 13.1-rwx`.

4. **Wait for the Release workflow.** It stops when the tag does not fit `Cargo.toml`. It runs the checks again, builds for all systems and makes a draft. `r` and `rw` become pre-releases, `rwx` a normal release. macOS and Windows may fail, then the draft has no files for them.
5. **Try a file from the draft**, look at the pictures in the artifacts of the workflow, write the release notes, and publish it. Now it is public.
6. **Fill in the packages:**

   ```sh
   tools/fill-packages 13.1-rwx
   ```

   It downloads `SHA256SUMS` from the release and writes finished files to `target/packages`.
7. **Update the AUR** (below).
8. **Update Homebrew, winget and Scoop**, but only after usrfm has run on macOS and Windows. See [packaging/README.md](https://github.com/usrutils/usrfm/blob/main/packaging/README.md).

To try the builds without a release, start the workflow by hand: Actions > Release > Run workflow. The files are then in its artifacts, and there is no draft.

`tools/make-installer-art.py` draws the pictures of the installers from the logo.

If the workflow fails because of a mistake in the source, correct it. As long as nothing was published, you can delete the tag and the draft and use the same version again. After that, changed code needs a new number.

## AUR

Each package has its own Git repository. The first `git clone` of a free name gives an empty one, and the first push creates the package.

```sh
git clone ssh://aur@aur.archlinux.org/usrfm-bin.git
cd usrfm-bin
cp ../usrfm/target/packages/aur/usrfm-bin/{PKGBUILD,.SRCINFO} .
makepkg --syncdeps --cleanbuild    # does it build?
git add PKGBUILD .SRCINFO
git commit -m "Update to 13.1-rwx"
git push
```

Do the same for `usrfm`. `usrfm-git` takes its version from Git when somebody builds it, so it only needs a push when its `PKGBUILD` changes.

If only the `PKGBUILD` changes and not usrfm, raise `pkgrel` and run `makepkg --printsrcinfo > .SRCINFO`.

## Install commands

For the website. They work after the first release is published.

| Channel | Command |
|---|---|
| Script, Linux and macOS | `curl -fsSL https://github.com/usrutils/usrfm/raw/main/packaging/install.sh \| sh` |
| Script, a certain version | the same with `\| sh -s -- --version 13.1-rwx` |
| Script, uninstall | the same with `\| sh -s -- --uninstall` |
| Arch, without the AUR | `sudo pacman -U ./usrfm-13.1-rwx-linux-x86_64.pkg.tar.zst` |
| Arch, ready to use | `paru -S usrfm-bin` |
| Arch, built from the release | `paru -S usrfm` |
| Arch, newest source | `paru -S usrfm-git` |
| Debian, Ubuntu | `sudo apt install ./usrfm-13.1-rwx-linux-x86_64.deb` |
| Fedora | `sudo dnf install ./usrfm-13.1-rwx-linux-x86_64.rpm` |
| Nix, try it | `nix run github:usrutils/usrfm` |
| Nix, install it | `nix profile install github:usrutils/usrfm` |

Later, after the tests on macOS and Windows:

| Channel | Command |
|---|---|
| Script, Windows (PowerShell) | `irm https://github.com/usrutils/usrfm/raw/main/packaging/install.ps1 \| iex` |
| Homebrew | `brew install usrutils/tap/usrfm` |
| winget | `winget install usrutils.usrfm` |
| Scoop | `scoop bucket add usrutils https://github.com/usrutils/scoop-bucket`, then `scoop install usrfm` |

Without `--version`, the scripts take the newest `rwx`. As long as there is none, they take the newest `rw`, and then the newest `r`.

The .deb, .rpm and .pkg.tar.zst do not come from a repository, so apt, dnf and pacman do not update them. Install the newer file to update.

No package adds an entry to autostart. usrfm does that itself when somebody turns on "Get ready at login". If you remove a package after that, delete `~/.config/autostart/org.usrutils.usrfm.desktop` too. `install.sh --uninstall` does it for you.

The programs for Linux need glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36 or later.

## Dates to know

GitHub removes the Ubuntu 22.04 runners on 17 April 2027. Then the release workflow has to build on 24.04, and the programs need glibc 2.39. A comment in `.github/workflows/release.yml` lists the places to change.
