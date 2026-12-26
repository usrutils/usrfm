# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
{
  description = "Fast file manager that works the same on every system";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = make: nixpkgs.lib.genAttrs systems (system: make nixpkgs.legacyPackages.${system});

      # 13.1.0-rwx in Cargo.toml is the version 13.1-rwx, see docs/versions.md.
      cargo = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package.version;
      parts = builtins.match "([0-9]+)\\.([0-9]+)\\.0-(r|rw|rwx)" cargo;
      fix = builtins.elemAt parts 1;
      version = "${builtins.elemAt parts 0}${if fix == "0" then "" else ".${fix}"}-${builtins.elemAt parts 2}";

      # GPUI loads these while it runs.
      libraries =
        pkgs: with pkgs; [
          libGL
          libxkbcommon
          vulkan-loader
          wayland
        ];
    in
    {
      packages = forAllSystems (pkgs: rec {
        default = usrfm;
        usrfm = pkgs.rustPlatform.buildRustPackage {
          pname = "usrfm";
          inherit version;
          src = self;
          cargoLock.lockFile = ./Cargo.lock;

          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = with pkgs; [
            fontconfig
            freetype
            libxcb
            libxkbcommon
          ];

          env.USRFM_COMMIT = self.shortRev or "";

          # They need Git and a home folder, and GitHub runs them for every commit.
          doCheck = false;

          postInstall = ''
            install -Dm644 -t $out/share/applications assets/linux/org.usrutils.usrfm.desktop
            install -Dm644 assets/logo/usrfm-icon-dark.svg \
              $out/share/icons/hicolor/scalable/apps/org.usrutils.usrfm.svg
          '';
          # Function names make crash reports readable.
          dontStrip = true;
          postFixup = ''
            patchelf --add-rpath ${pkgs.lib.makeLibraryPath (libraries pkgs)} $out/bin/usrfm
          '';

          meta = {
            description = "Fast file manager that works the same on every system";
            homepage = "https://fm.usrutils.org";
            license = pkgs.lib.licenses.eupl12;
            mainProgram = "usrfm";
            platforms = systems;
          };
        };
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.usrfm ];
          packages = with pkgs; [
            clippy
            rust-analyzer
            rustfmt
          ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (libraries pkgs);
        };
      });
    };
}
