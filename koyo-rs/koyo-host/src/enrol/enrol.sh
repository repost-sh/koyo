set -eu

host=$(uname -n)

say() {
	printf '%s\n' "$*"
}

fail() {
	printf '%s\n' "$*" >&2
	exit 1
}

# Whether the dotted version $1 is $2 or later, by their first two numbers.
at_least() {
	have_major=${1%%.*}
	have_minor=${1#*.}
	have_minor=${have_minor%%.*}
	need_major=${2%%.*}
	need_minor=${2#*.}
	need_minor=${need_minor%%.*}
	[ "$have_major" -gt "$need_major" ] ||
		{ [ "$have_major" -eq "$need_major" ] && [ "$have_minor" -ge "$need_minor" ]; }
}

# Whether $1 is dotted numbers.
dotted() {
	case $1 in
	'' | .* | *. | *..* | *[!0-9.]*) return 1 ;;
	esac
}

# Fails unless the folder $2 has room for $1 bytes four times over: the download, what it
# unpacks to, and room to spare.
room() {
	need=$(($1 / 262144 + 1))
	free=$(df -Pk "$2" | awk 'NR == 2 { print int($4 / 1024) }')
	[ "$free" -ge "$need" ] || fail "Koyo needs $need MB free in $2, and there's $free MB."
}

# Fetches the address $1, at most $2 bytes, into the file $3: over HTTPS alone, redirects
# included, as Koyo's updater fetches.
fetch() {
	curl --disable --fail --location --silent --show-error \
		--proto =https --proto-redir =https --connect-timeout 30 \
		--speed-limit 1024 --speed-time 60 \
		--max-filesize "$2" --output "$3" --url "$1" ||
		fail "Can't reach the release."
}

# Installs git where the host has none (docs/hosts.md H13), with the first the host has of the
# package managers of the systems Koyo for Linux runs on, as root or else through sudo. It
# answers nothing for the person, who answers what the package manager and sudo ask.
linux_git() {
	git --version >/dev/null 2>&1 && return 0
	manager=
	for known in apt-get dnf zypper pacman; do
		if command -v "$known" >/dev/null 2>&1; then
			manager=$known
			break
		fi
	done
	[ -n "$manager" ] ||
		fail "Koyo needs git on $host, and there's no package manager here it knows. Install git, then run this again."
	as=
	[ "$(id -u)" -eq 0 ] || as=sudo
	say "Installing git with $manager…"
	case $manager in
	apt-get) $as apt-get update && $as apt-get install git ;;
	pacman) $as pacman -S git ;;
	*) $as "$manager" install git ;;
	esac || fail "Koyo needs git on $host, and $manager didn't install it."
}

linux() {
	[ -n "${artifacts:-}" ] ||
		fail "The Koyo this came from can't add Linux hosts: it carries no Koyo for Linux."
	machine=$(uname -m)
	case $machine in
	x86_64)
		sha256=$x86_64_sha256
		bytes=$x86_64_bytes
		glibc=$x86_64_glibc
		;;
	aarch64)
		sha256=$aarch64_sha256
		bytes=$aarch64_bytes
		glibc=$aarch64_glibc
		;;
	*) fail "Koyo doesn't run on $machine processors." ;;
	esac
	libc=$(getconf GNU_LIBC_VERSION 2>/dev/null) ||
		fail "Koyo needs glibc $glibc or later, which $host doesn't have."
	libc=${libc#glibc }
	if ! { dotted "$libc" && at_least "$libc" "$glibc"; }; then
		fail "Koyo needs glibc $glibc or later, and $host has $libc."
	fi
	if ! { command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; }; then
		fail "$host doesn't run systemd, so Koyo can't keep running on it."
	fi
	room "$bytes" "$HOME"
	command -v ip >/dev/null 2>&1 || fail "Koyo needs the ip command on $host to find Tailscale."
	ip -6 -o address show | grep -q 'inet6 fd7a:115c:a1e0:' || fail "Tailscale isn't running here."
	linux_git

	root=$HOME/.local/share/koyo
	versions=$root/versions
	rm -rf "$versions"/*.partial
	if [ -d "$versions/$version" ]; then
		say "Koyo $version is on $host already."
		folder=$versions/$version
	else
		command -v curl >/dev/null 2>&1 || fail "Koyo needs curl on $host to download itself."
		folder=$versions/$version.partial
		download=$folder/download.tar.gz
		mkdir -p "$folder"
		say "Downloading Koyo $version…"
		fetch "$artifacts/koyo-$version-$machine-unknown-linux-gnu.tar.gz" "$bytes" "$download"
		weighs=$(wc -c <"$download" | tr -d ' ')
		sum=$(sha256sum "$download")
		if [ "$weighs" != "$bytes" ] || [ "${sum%% *}" != "$sha256" ]; then
			rm -rf "$folder"
			fail "The download isn't Koyo's."
		fi
		tar -x -z --no-same-owner -f "$download" -C "$folder" ||
			{ rm -rf "$folder"; fail "The download didn't unpack."; }
		rm "$download"
	fi
	"$folder/koyo" install || fail "Koyo $version doesn't run on $host."

	# koyo remote on lets this user linger where they may, and exits 3, having said why, where
	# only an administrator can: then sudo is asked once, and a host that would stop as SSH
	# closes isn't joined.
	on=0
	"$root/current/koyo" remote on || on=$?
	if [ "$on" -eq 3 ]; then
		say "Koyo needs sudo once to keep running after you log out."
		sudo loginctl enable-linger "$(id -un)" || exit 1
	elif [ "$on" -ne 0 ]; then
		exit 1
	fi

	"$root/current/koyo" remote join "$address" "$code" || exit 1
}

# Fetches the release the Mac feed offers, checks it's signed as this Mac's Koyo is, and puts
# the app in the folder $1, through a folder of its own beside it on the same volume.
fetch_app() {
	mkdir -p "$1"
	work=$(mktemp -d "$1/.Koyo.app.enrol.XXXXXX")
	trap 'hdiutil detach "$work/image" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT
	fetch "$feed" 65536 "$work/feed.json"
	latest=$(plutil -extract version raw -o - "$work/feed.json")
	weighs=$(plutil -extract bytes raw -o - "$work/feed.json")
	if ! { dotted "$latest" && dotted "$weighs"; }; then
		fail "The release's feed isn't Koyo's."
	fi
	room "$weighs" "$1"
	say "Downloading Koyo $latest…"
	fetch "${feed%/*}/Koyo-$latest.dmg" "$weighs" "$work/Koyo.dmg"
	codesign --verify --strict -R="$requirement" "$work/Koyo.dmg" 2>/dev/null ||
		fail "The download isn't Koyo's."
	mkdir "$work/image"
	hdiutil attach -nobrowse -readonly -noautoopen -noverify -mountpoint "$work/image" \
		"$work/Koyo.dmg" >/dev/null || fail "The download didn't open."
	ditto "$work/image/Koyo.app" "$work/Koyo.app" || fail "Koyo couldn't be copied out of the download."
	hdiutil detach "$work/image" >/dev/null
	codesign --verify --strict --deep -R="$requirement" "$work/Koyo.app" 2>/dev/null ||
		fail "The download isn't Koyo's."
	mv "$work/Koyo.app" "$1/Koyo.app"
}

mac() {
	[ -n "${feed:-}" ] ||
		fail "The Koyo this came from can't add Macs: it isn't a release."
	machine=$(uname -m)
	[ "$machine" = arm64 ] || fail "Koyo doesn't run on $machine Macs."
	ifconfig | grep -q 'inet6 fd7a:115c:a1e0:' || fail "Tailscale isn't running here."
	# A Mac's git comes with Apple's developer tools, which macOS installs only through a window
	# at its screen (xcode-select --install): nothing Apple documents installs them over SSH.
	git --version >/dev/null 2>&1 ||
		fail "Koyo needs git on $host, and macOS installs it only at the Mac's screen: run xcode-select --install there, then run this again."

	app=
	for place in /Applications "$HOME/Applications"; do
		if [ -d "$place/Koyo.app" ] &&
			codesign --verify --strict --deep -R="$requirement" "$place/Koyo.app" 2>/dev/null; then
			app=$place/Koyo.app
			say "Koyo is in $place already."
			break
		fi
	done
	if [ -z "$app" ]; then
		if [ -w /Applications ]; then place=/Applications; else place=$HOME/Applications; fi
		[ ! -e "$place/Koyo.app" ] ||
			fail "$place has a Koyo.app this Mac's Koyo didn't sign. Move it away, then run this again."
		fetch_app "$place"
		app=$place/Koyo.app
	fi

	"$app/Contents/MacOS/koyo" remote join "$address" "$code" || exit 1
	launchctl print "gui/$(id -u)" >/dev/null 2>&1 ||
		say "After a restart, this Mac stays offline until you log in to it over SSH."
}

say "Setting up Koyo on $host."
system=$(uname -s)
case $system in
Linux) linux ;;
Darwin) mac ;;
*) fail "Koyo doesn't run on $system." ;;
esac
