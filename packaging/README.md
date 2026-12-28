<!-- SPDX-FileCopyrightText: 2026 Arne K. -->
<!-- SPDX-License-Identifier: EUPL-1.2 -->

# Packages

[docs/releasing.md](../docs/releasing.md) says when to use what. `tools/fill-packages` puts the version and checksums into copies of these files.

| Folder or file | For | State |
|---|---|---|
| `aur/` | Arch: `usrfm-bin`, `usrfm`, `usrfm-git` | Ready for the first release |
| `nfpm.yaml`, `linux/` | `.deb`, `.rpm`, and `.pkg.tar.zst` for Arch | Made by the release workflow |
| `install.sh` | Linux and macOS, without root | Ready for the first release |
| `../flake.nix` | Nix on Linux | Not tried yet. Run `nix flake lock` once and commit `flake.lock` |
| `macos/` | `usrfm.app` | Made by the release workflow |
| `install.ps1` | Windows | **Held back** |
| `homebrew/` | The tap `usrutils/homebrew-tap` | **Held back** |
| `winget/` | Pull request to `microsoft/winget-pkgs` | **Held back** |
| `scoop/` | A bucket `usrutils/scoop-bucket` | **Held back** |

**Held back** means: do not publish it before usrfm has run on that system. [docs/testing-macos.md](../docs/testing-macos.md) is the test for macOS. Then remove `continue-on-error` for that system in both workflows as well.

## Versions

[docs/versions.md](../docs/versions.md) explains them. The package managers sort them like this:

| | Version | Sorts right |
|---|---|---|
| pacman, apt, dnf | `13.1rwx`, a hyphen is not allowed | Yes |
| `usrfm-git` | `13.1rwx.r4.ga1b2c3d`, 4 commits after 13.1-rwx | Yes, after that release and before every later one |
| Homebrew, winget, Scoop | `13.1-rwx` | Yes, going by their source code |
| cargo-binstall | Not possible | |

cargo-binstall only knows the version from `Cargo.toml`, such as 13.1.0-rwx, and cannot turn it into the tag 13.1-rwx. It also looks for programs on crates.io, and usrfm is not there. So there is no entry for it in `Cargo.toml`.

`cargo install usrfm` does not work either. All packages that compile usrfm use its source archive or its repository, because a changed part of GPUI is in the `vendor` folder. Nix takes crates with a path from the source, so that folder needs nothing extra there.

## Homebrew

It is a formula and not a cask. Homebrew marks apps from casks as downloaded, and macOS then blocks them because the signature is ad hoc. It does not mark files from a formula. The formula also works on Linux.

To publish it, make the repository `usrutils/homebrew-tap` and copy `usrfm.rb` into its folder `Formula`.

## winget

Check the files with `winget validate` and `winget install --manifest` on Windows, then open a pull request that adds them in `manifests/u/usrutils/usrfm/VERSION/`. winget makes no entry in the start menu for programs from a zip file. An installer would be needed for that.

## Scoop

Make the repository `usrutils/scoop-bucket` and copy `usrfm.json` into its folder `bucket`.
