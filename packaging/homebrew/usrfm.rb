# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2

# For the tap usrutils/homebrew-tap. tools/fill-packages fills in what is between @ signs.
class Usrfm < Formula
  desc "Fast file manager that works the same on every system"
  homepage "https://fm.usrutils.org"
  version "@VERSION@"
  license "EUPL-1.2"

  on_macos do
    on_arm do
      url "https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-macos-aarch64.tar.gz"
      sha256 "@SHA256_MACOS_AARCH64@"
    end
    on_intel do
      url "https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-macos-x86_64.tar.gz"
      sha256 "@SHA256_MACOS_X86_64@"
    end
    depends_on macos: :monterey
  end

  on_linux do
    on_arm do
      url "https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-aarch64.tar.gz"
      sha256 "@SHA256_LINUX_AARCH64@"
    end
    on_intel do
      url "https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-x86_64.tar.gz"
      sha256 "@SHA256_LINUX_X86_64@"
    end
    depends_on "libxcb"
    depends_on "libxkbcommon"
    depends_on "vulkan-loader"
    depends_on "wayland"
  end

  def install
    if OS.mac?
      prefix.install "usrfm.app"
      bin.write_exec_script prefix/"usrfm.app/Contents/MacOS/usrfm"
    else
      bin.install "usrfm"
      (share/"applications").install "org.usrutils.usrfm.desktop"
      (share/"icons/hicolor/scalable/apps").install "org.usrutils.usrfm.svg"
    end
  end

  def caveats
    on_macos do
      <<~EOS
        To have usrfm in Launchpad and Spotlight, link the app:
          ln -sfn #{opt_prefix}/usrfm.app ~/Applications/usrfm.app
      EOS
    end
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/usrfm --version")
  end
end
