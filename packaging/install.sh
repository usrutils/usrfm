#!/bin/sh
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Installs usrfm from a GitHub release for the current user, without root. Linux and macOS.
#
#   curl -fsSL https://github.com/usrutils/usrfm/raw/main/packaging/install.sh | sh
#
# Run it again to update. Options: see --help.
#
# What it writes on Linux:
#   ~/.local/bin/usrfm
#   ~/.local/share/applications/org.usrutils.usrfm.desktop
#   ~/.local/share/icons/hicolor/scalable/apps/org.usrutils.usrfm.svg
# On macOS:
#   ~/Applications/usrfm.app
#   ~/.local/bin/usrfm, a link into the app
#
# The checksum finds broken downloads. It comes from the same place as the program, so it does not
# help against somebody who can change the release.

set -eu

REPO=usrutils/usrfm
ID=org.usrutils.usrfm
# The programs are built on Ubuntu 22.04.
GLIBC=2.35
# For tests with another server.
API=${USRFM_INSTALL_API:-https://api.github.com/repos/$REPO/releases?per_page=100}
DOWNLOAD=${USRFM_INSTALL_DOWNLOAD:-https://github.com/$REPO/releases/download}

# Colors and drawings only for somebody who looks at it: not in files, not with NO_COLOR, and not in
# terminals that cannot show them.
fancy=no
if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-dumb}" != dumb ]; then
	case ${LC_ALL:-${LC_CTYPE:-${LANG:-}}} in
	*UTF-8* | *utf-8* | *UTF8* | *utf8*) fancy=yes ;;
	esac
fi
if [ $fancy = yes ]; then
	esc=$(printf '\033')
	reset="${esc}[0m" bold="${esc}[1m" dim="${esc}[2m" red="${esc}[31m"
	case ${COLORTERM:-} in
	truecolor | 24bit) green="${esc}[38;2;63;209;95m" ;;
	*) green="${esc}[32m" ;;
	esac
else
	esc='' reset='' bold='' dim='' red='' green=''
fi

say() { printf '%s\n' "$*"; }
# One finished step.
ok() {
	if [ $fancy = yes ]; then
		printf '\r%s[K  %s✓%s %s\n' "$esc" "$green" "$reset" "$1"
	else
		say "$1"
	fi
}
# A path as people write it.
short() {
	case $1 in
	"$HOME"/*) printf '~%s' "${1#"$HOME"}" ;;
	*) printf '%s' "$1" ;;
	esac
}
note() {
	if [ $fancy = yes ]; then
		printf '    %s%s%s\n' "$dim" "$1" "$reset"
	else
		say "$1"
	fi
}
die() {
	if [ $fancy = yes ]; then
		printf '\r%s[K  %s✗ %s%s\n' "$esc" "$red" "$1" "$reset" >&2
	else
		printf 'install.sh: %s\n' "$1" >&2
	fi
	shift
	for line in "$@"; do
		printf '    %s\n' "$line" >&2
	done
	exit 1
}
# Drawn by tools/make-installer-art.py --shell.
logo() {
	[ $fancy = yes ] || return 0
	w="$reset$bold" g="$reset$green"
	printf '\n'
	while IFS= read -r line; do
		printf '  %s%s\n' "$line" "$reset"
		sleep 0.04 2>/dev/null || true
	done <<EOF
 ${w}▄ ▄  ${g}█████${w}█▄               ▄▄
${w}▄█▄█▄ ${g}█▀███▀█  ${w}▄▄▄▄ ▄ ▄▄   █  ▀ ▄▄ ▄
${w}▄█▄█▄ ${g}█ ███ █ ${w}▀▄▄▄  █▀  ▀ ▀█▀   █ █ █
 ${w}█ █  ${g}█▄▀▀▄ █ ${w}▄▄▄▄▀ █      █    █ █ █
      ${g}███████
EOF
	printf '\n'
}
has() { command -v "$1" >/dev/null 2>&1; }

usage() {
	cat <<EOF
Installs usrfm for the current user, without root.

Usage: install.sh [OPTION]

  --version VERSION  Install this version, for example 13.1-rwx
  --uninstall        Remove usrfm. Your settings stay
  -h, --help         Show this help

Without --version it takes the newest finished version (rwx). If there is none yet, it takes the
newest late test (rw), and then the newest early test (r).
EOF
}

version=
uninstall=no
while [ $# -gt 0 ]; do
	case $1 in
	--version)
		[ $# -ge 2 ] || die "--version needs a version, for example 13.1-rwx"
		version=$2
		shift
		;;
	--version=*) version=${1#--version=} ;;
	--uninstall) uninstall=yes ;;
	-h | --help)
		usage
		exit 0
		;;
	*) die "unknown option $1" "Try --help." ;;
	esac
	shift
done
if [ -n "$version" ]; then
	# It becomes part of an address and of file names.
	printf '%s\n' "$version" | grep -Eqx '[1-9][0-9]*(\.[1-9][0-9]*)?-(r|rw|rwx)' ||
		die "$version is not a version of usrfm" "They look like 13-rw or 13.1-rwx."
fi

case ${HOME:-} in
/*) ;;
*) die "HOME is not set, so there is no place to install to" ;;
esac
bin=$HOME/.local/bin
apps=$HOME/.local/share/applications
icons=$HOME/.local/share/icons/hicolor
mac_app=$HOME/Applications/usrfm.app

system=$(uname -s)
case $system in
Linux) system=linux ;;
Darwin) system=macos ;;
*)
	die "there is no usrfm for $system" "It runs on Linux, macOS and Windows." \
		"For Windows there is install.ps1."
	;;
esac

# For Exec= in a desktop entry. It is unescaped twice, once as a string and once as a quoted
# argument, and %% stands for a %.
quoted() {
	printf '%s\n' "$1" | sed -e 's/\\/\\\\\\\\/g' -e 's/["`$]/\\\\&/g' -e 's/%/%%/g'
}

update_menus() {
	if has update-desktop-database; then
		update-desktop-database -q "$apps" 2>/dev/null || true
	fi
	if has gtk-update-icon-cache; then
		gtk-update-icon-cache -q -t -f "$icons" 2>/dev/null || true
	fi
}

logo
if [ "$uninstall" = yes ]; then
	removed=no
	if [ "$system" = linux ]; then
		set -- "$bin/usrfm" "$apps/$ID.desktop" "$icons/scalable/apps/$ID.svg"
	else
		set -- "$bin/usrfm" "$mac_app"
	fi
	for path in "$@"; do
		if [ -e "$path" ] || [ -L "$path" ]; then
			rm -rf -- "$path"
			ok "Removed $(short "$path")"
			removed=yes
		fi
	done
	if [ "$removed" = no ]; then
		say "usrfm is not installed in $HOME/.local"
		exit 0
	fi
	if [ "$system" = linux ]; then
		# usrfm writes this itself for "Get ready at login". Another usrfm can have its own.
		login=${XDG_CONFIG_HOME:-$HOME/.config}/autostart/$ID.desktop
		if grep -Fqs "Exec=\"$(quoted "$bin/usrfm")\" --background" "$login"; then
			rm -f -- "$login"
			ok "Removed $(short "$login")"
		fi
		update_menus
	fi
	note "Your settings are still there, in $(short "${XDG_CONFIG_HOME:-$HOME/.config}/usrutils/usrfm")."
	exit 0
fi

arch=$(uname -m)
case $arch in
x86_64 | amd64) arch=x86_64 ;;
aarch64 | arm64) arch=aarch64 ;;
*) die "there is no usrfm for the processor $arch" "There are builds for x86_64 and aarch64." ;;
esac
if [ "$system" = macos ]; then
	# A shell for Intel on an Apple processor says x86_64.
	if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = 1 ]; then
		arch=aarch64
	fi
else
	libc=$(getconf GNU_LIBC_VERSION 2>/dev/null || true)
	case $libc in
	"glibc "*) libc=${libc#glibc } ;;
	*) die "usrfm needs a Linux with glibc" "Systems with musl, like Alpine, have to build it from source." ;;
	esac
	oldest=$(printf '%s\n%s\n' "$GLIBC" "$libc" | sort -t . -k 1,1n -k 2,2n | head -n 1)
	[ "$oldest" = "$GLIBC" ] ||
		die "usrfm needs glibc $GLIBC or newer, and this system has $libc" "You can build it from source."
fi

# Only https, also after a redirect. Tests give their own address.
fetch() {
	case $1 in
	https://*) https=yes ;;
	*) https=no ;;
	esac
	if has curl; then
		if [ $https = yes ]; then
			curl -fsSL --proto '=https' --tlsv1.2 -o "$2" -- "$1"
		else
			curl -fsSL -o "$2" -- "$1"
		fi
	elif has wget; then
		wget -q -O "$2" -- "$1"
	else
		die "neither curl nor wget is installed"
	fi
}

megabytes() { printf '%s.%s' $(($1 / 1000000)) $(($1 % 1000000 / 100000)); }

# Like fetch, with a bar. $3 is the size in bytes, or nothing if it is not known.
fetch_with_bar() {
	if [ $fancy = no ]; then
		fetch "$1" "$2"
		return
	fi
	: >"$2"
	fetch "$1" "$2" &
	loading=$!
	printf '%s[?25l' "$esc"
	while kill -0 "$loading" 2>/dev/null; do
		bar "$(wc -c <"$2")" "$3"
		sleep 0.1 2>/dev/null || sleep 1
	done
	result=0
	wait "$loading" || result=$?
	loading=
	printf '\r%s[K%s[?25h' "$esc" "$esc"
	return $result
}
bar() {
	now=$(($1))
	if [ -z "$2" ]; then
		printf '\r%s[K  %s↓%s %s MB' "$esc" "$green" "$reset" "$(megabytes "$now")"
		return
	fi
	[ "$now" -le "$2" ] || now=$2
	full=$((now * 30 / $2)) done='' rest=''
	i=0
	while [ $i -lt 30 ]; do
		if [ $i -lt $full ]; then done="$done█"; else rest="$rest░"; fi
		i=$((i + 1))
	done
	printf '\r%s[K  %s%s%s%s%s %3s%%  %s%s of %s MB%s' "$esc" "$green" "$done" "$dim" "$rest" "$reset" \
		$((now * 100 / $2)) "$dim" "$(megabytes "$now")" "$(megabytes "$2")" "$reset"
}

checksum() {
	if has sha256sum; then
		sha256sum -- "$1"
	elif has shasum; then
		shasum -a 256 -- "$1"
	else
		die "neither sha256sum nor shasum is installed, so the download cannot be checked"
	fi | cut -d ' ' -f 1
}

tmp=$(mktemp -d)
loading=
finish() {
	if [ -n "$loading" ]; then
		kill "$loading" 2>/dev/null || true
	fi
	if [ $fancy = yes ]; then
		printf '%s[?25h' "$esc"
	fi
	rm -rf -- "$tmp"
}
trap finish EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

if [ -z "$version" ]; then
	fetch "$API" "$tmp/releases" ||
		die "cannot read the list of releases" "Check your network, or name a version with --version."
	# The newest one is first.
	tags=$(grep -Eo '"tag_name": *"[^"]*"' "$tmp/releases" | cut -d '"' -f 4 || true)
	for letters in rwx rw r; do
		version=$(printf '%s\n' "$tags" | grep -Ex "[1-9][0-9]*(\.[1-9][0-9]*)?-$letters" | head -n 1 || true)
		[ -z "$version" ] || break
	done
	[ -n "$version" ] || die "there is no release of usrfm yet"
fi

name=usrfm-$version-$system-$arch
case $system in
linux) shown=Linux ;;
*) shown=macOS ;;
esac
# Only the list of releases says how large it is. Without it, the bar just counts.
size=
if [ -f "$tmp/releases" ]; then
	size=$(tr ',' '\n' <"$tmp/releases" | awk -v name="\"$name.tar.gz\"" '
		/"name":/ { found = index($0, name) > 0 }
		found && /"size":/ { gsub(/[^0-9]/, ""); print; exit }')
fi
if [ $fancy = yes ]; then
	printf '  %sInstalling usrfm %s%s %sfor %s on %s%s\n\n' "$bold" "$version" "$reset" "$dim" "$shown" "$arch" "$reset"
else
	say "Downloading usrfm $version for $shown on $arch"
fi
fetch_with_bar "$DOWNLOAD/$version/$name.tar.gz" "$tmp/usrfm.tar.gz" "$size" ||
	die "cannot download $name.tar.gz" "Check your network, and if this version has a file for your system:" \
		"https://github.com/$REPO/releases/tag/$version"
fetch "$DOWNLOAD/$version/SHA256SUMS" "$tmp/SHA256SUMS" || die "cannot download SHA256SUMS"
wanted=$(awk -v name="$name.tar.gz" '$2 == name || $2 == "*" name { print $1; exit }' "$tmp/SHA256SUMS")
[ -n "$wanted" ] || die "SHA256SUMS has no line for $name.tar.gz"
[ "$(checksum "$tmp/usrfm.tar.gz")" = "$wanted" ] ||
	die "the checksum of $name.tar.gz is wrong, so nothing was installed" "Please try again."
if [ $fancy = yes ]; then
	ok "Downloaded $(megabytes "$(($(wc -c <"$tmp/usrfm.tar.gz")))") MB, and the checksum is right"
fi

tar -xzf "$tmp/usrfm.tar.gz" -C "$tmp"
new=$tmp/$name

mkdir -p -- "$bin"
if [ "$system" = macos ]; then
	"$new/usrfm.app/Contents/MacOS/usrfm" --version >/dev/null ||
		die "usrfm does not start on this Mac, so nothing was installed" "It needs macOS 12 or newer."
	mkdir -p -- "$HOME/Applications"
	rm -rf -- "$mac_app"
	mv -- "$new/usrfm.app" "$mac_app"
	ln -sf -- "$mac_app/Contents/MacOS/usrfm" "$bin/usrfm"
	ok "Installed $(short "$mac_app")"
else
	# This finds missing libraries, before anything is replaced.
	"$new/usrfm" --version >/dev/null ||
		die "usrfm does not start here, so nothing was installed" \
			"If a library is missing, install fontconfig, freetype, libxkbcommon and libxkbcommon-x11 with" \
			"the package manager of your system."

	# xdg-mime overlooks usrfm when its entry has quotes, as those of 1-rw and 2-rw had.
	is_chosen() {
		awk -v line="inode/directory=$ID.desktop" '
			/^\[/ { inside = $0 == "[Default Applications]" }
			inside && index($0, line) == 1 { found = 1 }
			END { exit !found }
		' "${XDG_CONFIG_HOME:-$HOME/.config}/mimeapps.list" 2>/dev/null
	}
	default_file_manager() {
		if is_chosen; then
			echo "$ID.desktop"
		elif has xdg-mime; then
			xdg-mime query default inode/directory 2>/dev/null || true
		fi
	}
	default=$(default_file_manager)

	# A running usrfm keeps its old file.
	cp -- "$new/usrfm" "$bin/usrfm.new"
	chmod 755 "$bin/usrfm.new"
	mv -f -- "$bin/usrfm.new" "$bin/usrfm"
	mkdir -p -- "$apps" "$icons/scalable/apps"
	cp -- "$new/$ID.svg" "$icons/scalable/apps/$ID.svg"
	# The app menu does not look into ~/.local/bin on every desktop.
	case $bin in
	*[!A-Za-z0-9/._+-]*) command=\"$(quoted "$bin/usrfm")\" ;;
	# xdg-mime does not understand quotes.
	*) command=$bin/usrfm ;;
	esac
	while IFS= read -r line; do
		case $line in
		Exec=*) printf 'Exec=%s %%f\n' "$command" ;;
		*) printf '%s\n' "$line" ;;
		esac
	done <"$new/$ID.desktop" >"$apps/$ID.desktop"
	update_menus
	ok "Installed $(short "$bin/usrfm")"

	# Without a choice by the user, the desktop takes the first app that can open folders, and that
	# can now be usrfm. Write down the app that was used so far.
	if [ -n "$default" ] && [ "$default" != "$ID.desktop" ] && [ "$(default_file_manager)" != "$default" ]; then
		mkdir -p -- "${XDG_CONFIG_HOME:-$HOME/.config}"
		xdg-mime default "$default" inode/directory || true
		note "$default is still your default file manager."
	fi
fi

if [ $fancy = yes ]; then
	[ "$system" = macos ] || ok "Added usrfm to your app menu"
	printf '\n'
	case :${PATH:-}: in
	*:"$bin":*) printf '  Open it from your apps, or type %s%susrfm%s\n' "$bold" "$green" "$reset" ;;
	*)
		printf '  Open it from your apps, or type %s%s%s/usrfm%s\n' "$bold" "$green" "$(short "$bin")" "$reset"
		note "$(short "$bin") is not in PATH, so in a terminal usrfm needs its full path."
		;;
	esac
	printf '  %shttps://fm.usrutils.org%s\n\n' "$dim" "$reset"
else
	case :${PATH:-}: in
	*:"$bin":*) ;;
	*) say "$bin is not in PATH, so in a terminal usrfm needs its full path." ;;
	esac
fi
