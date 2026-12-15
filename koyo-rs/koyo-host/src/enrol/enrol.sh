set -eu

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

# The first the host has of the package managers of the systems Koyo for Linux runs on; it fails
# where the host has none of them.
package_manager() {
	for known in apt-get dnf zypper pacman; do
		if command -v "$known" >/dev/null 2>&1; then
			printf '%s\n' "$known"
			return 0
		fi
	done
	return 1
}

# Installs the packages named after the package manager $1, as root or else through sudo, and
# answers yes to it itself, so it never waits on the person: apt-get's -y with debconf told to
# ask nothing, dnf's -y, zypper's --non-interactive, pacman's --noconfirm. What sudo asks is the
# person's to answer.
install_packages() {
	manager=$1
	shift
	case $manager in
	apt-get) $as apt-get update && $as env DEBIAN_FRONTEND=noninteractive apt-get install -y "$@" ;;
	dnf) $as dnf install -y "$@" ;;
	zypper) $as zypper --non-interactive install "$@" ;;
	pacman) $as pacman -S --noconfirm "$@" ;;
	esac
}

# Installs git where the host has none (docs/hosts.md H13), with the package manager the host
# has (install_packages).
linux_git() {
	git --version >/dev/null 2>&1 && return 0
	manager=$(package_manager) ||
		fail "Koyo needs git on $host, and there's no package manager here it knows. Install git, then run this again."
	say "Installing git with $manager"
	install_packages "$manager" git || fail "Koyo needs git on $host, and $manager didn't install it."
}

# Installs Incus where the server has none, as git is: its containers alone where the system
# packages them apart (Debian's incus-base), and btrfs-progs, which Koyo's storage takes and
# Incus doesn't pull (docs/cloud.md 1.3); and btrfs-progs alone where Incus is there but its
# mkfs.btrfs isn't where root finds it: on this PATH or in the system's sbin folders, which a
# user's PATH may lack. Then lxcfs, which shows a container its own limits and is left stopped by
# the install, is enabled and started.
linux_incus() {
	incus=
	incus --version >/dev/null 2>&1 || incus=missing
	btrfs=
	(PATH=$PATH:/usr/local/sbin:/usr/sbin:/sbin; command -v mkfs.btrfs) >/dev/null 2>&1 || btrfs=missing
	if [ -n "$incus$btrfs" ]; then
		needed=Incus
		[ -n "$incus" ] || needed=btrfs-progs
		manager=$(package_manager) ||
			fail "Koyo needs $needed on $host, and there's no package manager here that has it. Install $needed, then run this again."
		packages=btrfs-progs
		if [ -n "$incus" ]; then
			case $manager in
			apt-get) packages="incus-base $packages" ;;
			*) packages="incus $packages" ;;
			esac
		fi
		say "Installing $needed with $manager"
		install_packages "$manager" $packages || fail "Koyo needs $needed on $host, and $manager didn't install it."
	fi
	if ! { systemctl is-enabled --quiet lxcfs.service && systemctl is-active --quiet lxcfs.service; }; then
		$as systemctl enable --now lxcfs.service ||
			fail "Koyo needs lxcfs running on $host, and it didn't start."
	fi
}

# Lets Koyo's containers reach this server's DHCP and DNS on Koyo's bridge, koyobr0, and nothing
# else of it, through the firewall it runs, where it's one Koyo knows (docs/cloud.md 3.1):
# firewalld, running; else ufw, active; else the ruleset nftables.service loads. What the
# containers send on, out through Incus's NAT, stays open. The bridge isn't there yet (the
# workspace service makes it), so every rule names it. A firewall Koyo doesn't know is left as it
# is, and the workspace service's check of the containers' network finds what it drops (6.6).
linux_firewall() {
	if systemctl is-active --quiet firewalld.service; then
		firewalld_through
	elif ufw_active; then
		ufw_through
	elif systemctl is-enabled --quiet nftables.service; then
		nftables_through
	fi
}

# Puts koyobr0 in firewalld's zone koyo, and lets what comes from it go anywhere but this server
# by the policy koyo-out, each written for good and then loaded by a reload (firewalld 0.9 or later,
# which has policies). The running firewall has both once they're loaded.
firewalld_through() {
	$as firewall-cmd --zone=koyo --query-interface=koyobr0 >/dev/null 2>&1 &&
		$as firewall-cmd --policy=koyo-out --query-ingress-zone=koyo >/dev/null 2>&1 && return 0
	say "Letting Koyo's containers through firewalld"
	firewalld_zone | $as install -D -m 644 /dev/stdin /etc/firewalld/zones/koyo.xml &&
		firewalld_policy | $as install -D -m 644 /dev/stdin /etc/firewalld/policies/koyo-out.xml &&
		$as firewall-cmd --reload >/dev/null ||
		fail "Koyo couldn't let its containers through firewalld on $host."
}

# Koyo's zone: DHCP, DHCPv6 and DNS in from koyobr0, and IPv6's neighbour discovery, without which
# no IPv6 packet, DHCPv6's included, finds its way on the bridge; everything else in is dropped.
firewalld_zone() {
	cat <<-'EOF'
	<?xml version="1.0" encoding="utf-8"?>
	<zone target="DROP">
	  <short>Koyo</short>
	  <description>Koyo's containers on koyobr0: this server's DHCP and DNS, and nothing else of it.</description>
	  <interface name="koyobr0"/>
	  <service name="dhcp"/>
	  <service name="dhcpv6"/>
	  <service name="dns"/>
	  <icmp-block-inversion/>
	  <icmp-block name="neighbour-advertisement"/>
	  <icmp-block name="neighbour-solicitation"/>
	  <icmp-block name="router-solicitation"/>
	</zone>
	EOF
}

# Koyo's policy: what comes from the zone koyo goes on to any other zone, through Incus's NAT.
firewalld_policy() {
	cat <<-'EOF'
	<?xml version="1.0" encoding="utf-8"?>
	<policy target="ACCEPT">
	  <short>Koyo out</short>
	  <description>Koyo's containers on koyobr0 reach anywhere but this server.</description>
	  <ingress-zone name="koyo"/>
	  <egress-zone name="ANY"/>
	</policy>
	EOF
}

# Whether ufw is here, where root finds it, and active, which only root may ask, in words that
# aren't translated.
ufw_active() {
	(PATH=$PATH:/usr/local/sbin:/usr/sbin:/sbin; command -v ufw) >/dev/null 2>&1 || return 1
	case $($as env LC_ALL=C ufw status 2>/dev/null) in
	'Status: active'*) ;;
	*) return 1 ;;
	esac
}

# Allows DHCP, DHCPv6 and DNS in on koyobr0, and routes it both ways, each rule ufw doesn't have
# yet, in the words ufw shows them in; ufw keeps them.
ufw_through() {
	cant="Koyo couldn't let its containers through ufw on $host."
	added=$($as ufw show added) || fail "$cant"
	said=
	for rule in 'allow in on koyobr0 to any port 53,67,547 proto udp' \
		'allow in on koyobr0 to any port 53 proto tcp' \
		'route allow in on koyobr0' 'route allow out on koyobr0'; do
		printf '%s\n' "$added" | grep -qxF "ufw $rule" && continue
		[ -n "$said" ] || say "Letting Koyo's containers through ufw"
		said=1
		$as ufw $rule >/dev/null || fail "$cant"
	done
}

# Installs and starts Koyo's own unit for nftables. nftables keeps an accept from undoing a drop
# in another chain (docs/cloud.md 1.3), so the person's own chains must take Koyo's rules, and
# their /etc/nftables.conf is theirs: the unit puts the rules in the ruleset each time
# nftables.service loads it, at boot, on a restart and on a reload.
nftables_through() {
	systemctl is-enabled --quiet koyo-nftables.service &&
		systemctl is-active --quiet koyo-nftables.service && return 0
	say "Letting Koyo's containers through nftables"
	nftables_program | $as install -D -m 755 /dev/stdin /usr/local/lib/koyo/nftables &&
		nftables_unit | $as install -D -m 644 /dev/stdin /etc/systemd/system/koyo-nftables.service &&
		$as systemctl daemon-reload &&
		$as systemctl enable --now koyo-nftables.service ||
		fail "Koyo couldn't let its containers through nftables on $host."
}

# Koyo's unit for nftables: run after nftables.service each time it starts, restarts or reloads.
nftables_unit() {
	cat <<-'EOF'
	[Unit]
	Description=Lets Koyo's containers through nftables
	After=nftables.service
	PartOf=nftables.service
	ReloadPropagatedFrom=nftables.service

	[Service]
	Type=oneshot
	RemainAfterExit=yes
	ExecStart=/usr/local/lib/koyo/nftables
	ExecReload=/usr/local/lib/koyo/nftables

	[Install]
	WantedBy=nftables.service
	EOF
}

# The program Koyo's unit for nftables runs: Koyo's two rules first in each filter chain on the
# input hook of an ip, ip6 or inet table whose policy is drop, each where the chain hasn't it.
nftables_program() {
	cat <<-'EOF'
	#!/bin/sh
	# Koyo's, from Add Server: koyo-nftables.service runs it each time nftables.service loads the
	# ruleset. It lets Koyo's containers on koyobr0 reach this server's DHCP and DNS through each
	# input chain that drops what it doesn't accept, putting Koyo's two rules first in it.
	set -eu
	chains=$(nft list chains)
	printf '%s\n' "$chains" |
	    awk '$1 == "table" { family = $2; table = $3 }
	        $1 == "chain" { chain = $2 }
	        /type filter hook input / && /policy drop;/ && family ~ /^(inet|ip|ip6)$/ { print family, table, chain }' |
	    while read -r family table chain; do
	        for rule in 'iifname "koyobr0" tcp dport 53 accept comment "koyo"' \
	            'iifname "koyobr0" udp dport { 53, 67, 547 } accept comment "koyo"'; do
	            nft list chain "$family" "$table" "$chain" | grep -qF "$rule" ||
	                nft insert rule "$family" "$table" "$chain" "$rule"
	        done
	    done
	EOF
}

# Fails where Koyo already runs as this user, from an earlier Add Host (docs/cloud.md 6.6): its
# gateway's job is registered with this user's service manager, as `koyo remote on` registers it
# and `koyo remote remove` takes it away, given the name that gateway has in the pool: the
# server's own, as uname -n says it. The user koyo's own Koyo is the one this installs.
earlier() {
	user=$(id -un)
	[ "$user" != koyo ] || return 0
	[ ! -e "${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/codes.koyo.desktop.gateway.service" ] ||
		fail "$host already runs Koyo as $user, from an earlier Add Host. Remove it there (~/.local/share/koyo/current/koyo remote remove $(uname -n)), then run this again."
}

# Makes the user Koyo runs as on a server, koyo (docs/cloud.md C10), where there's none: a system
# user, its home made with it, and bash. Then reads its uid, home and shell.
koyo_user() {
	if ! entry=$(getent passwd koyo); then
		say "Making the user koyo, which Koyo runs as on $host"
		$as useradd --system --user-group --home-dir /var/lib/koyo --create-home --shell /bin/bash koyo ||
			fail "Koyo couldn't make the user koyo on $host."
		entry=$(getent passwd koyo)
	fi
	IFS=: read -r name password uid gid gecos home shell <<-EOF
	$entry
	EOF
}

# Readies the user koyo (docs/cloud.md 3.1): in incus-admin, which drives Incus without sudo; its
# user manager and every unit under it last to be killed when memory runs out, by a drop-in of the
# system's, as a user's own unit can't lower its kill order; and its manager kept running with
# nobody logged in. A manager that ran before its group or drop-in changed is restarted to take
# them, and one that doesn't run is started, for `koyo remote on` to find.
koyo_ready() {
	unit=user@$uid.service
	unready="Koyo couldn't set up the user koyo on $host."
	ran=
	if systemctl is-active --quiet "$unit"; then
		ran=1
	fi
	changed=
	case " $(id -nG koyo) " in
	*" incus-admin "*) ;;
	*)
		$as usermod -aG incus-admin koyo || fail "$unready"
		changed=1
		;;
	esac
	if [ "$(systemctl show --property=OOMScoreAdjust --value "$unit")" != -900 ]; then
		printf '[Service]\nOOMScoreAdjust=-900\n' |
			$as install -D -m 644 /dev/stdin "/etc/systemd/system/$unit.d/koyo.conf" &&
			$as systemctl daemon-reload || fail "$unready"
		changed=1
	fi
	if [ "$(loginctl show-user koyo --property=Linger --value 2>/dev/null)" != yes ]; then
		$as loginctl enable-linger koyo || fail "$unready"
	fi
	if [ -n "$changed" ] && [ -n "$ran" ]; then
		$as systemctl restart "$unit" || fail "$unready"
	elif ! systemctl is-active --quiet "$unit"; then
		$as systemctl start "$unit" || fail "$unready"
	fi
}

# Makes sure Incus answers the user koyo (docs/cloud.md 3.1): its socket enabled, to listen
# after a restart, and listening, as root or else through sudo. Where Incus doesn't answer, as
# where its socket's unit outlived the socket file it listens at (a purge of Incus takes the file
# with /var/lib/incus and leaves the unit running, which installing Incus again doesn't restart),
# its socket and daemon are restarted, and it's asked again; where it still doesn't answer, what
# systemctl and Incus said stands above the sentence.
incus_running() {
	cant="Koyo couldn't start Incus on $host."
	if ! { systemctl is-enabled --quiet incus.socket && systemctl is-active --quiet incus.socket; }; then
		$as systemctl enable --now incus.socket || fail "$cant"
	fi
	incus_answers 2>/dev/null && return 0
	say "Restarting Incus, which doesn't answer on $host"
	{ $as systemctl restart incus.socket incus.service && incus_answers; } || fail "$cant"
}

# Whether Incus answers the user koyo as the workspace service asks it: its REST API at its
# socket, /var/lib/incus/unix.socket, asked by Incus's own client as koyo, in an environment of
# koyo's own, of the group incus-admin, which may use that socket (koyo_ready).
incus_answers() {
	$to env -i HOME="$home" PATH="$PATH" incus info local: >/dev/null
}

# The release's artifact for this processor: its hash, its size and the oldest glibc it runs on.
artifact() {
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
}

# Probes the server, then, as root or else through sudo, makes and readies the user koyo, installs
# git and Incus, lets Koyo's containers through the server's firewall and makes sure Incus answers
# koyo; each step tests its result first. Then runs this script again as koyo
# (koyo_install): this script is the command's $0, in base64 (koyo_host::enrol::command). koyo
# gets an environment of its own: its home and shell, its user manager's folder, and this PATH.
linux() {
	[ -n "${artifacts:-}" ] ||
		fail "The Koyo this came from can't add Linux hosts: it carries no Koyo for Linux."
	artifact
	libc=$(getconf GNU_LIBC_VERSION 2>/dev/null) ||
		fail "Koyo needs glibc $glibc or later, which $host doesn't have."
	libc=${libc#glibc }
	if ! { dotted "$libc" && at_least "$libc" "$glibc"; }; then
		fail "Koyo needs glibc $glibc or later, and $host has $libc."
	fi
	if ! { command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; }; then
		fail "$host doesn't run systemd, so Koyo can't keep running on it."
	fi
	command -v ip >/dev/null 2>&1 || fail "Koyo needs the ip command on $host to find Tailscale."
	ip -6 -o address show | grep -q 'inet6 fd7a:115c:a1e0:' || fail "Tailscale isn't running here."
	earlier

	as=
	[ "$(id -u)" -eq 0 ] || as=sudo
	if [ "$(id -un)" = koyo ]; then
		to=
	elif [ -z "$as" ]; then
		to='runuser -u koyo --'
	else
		to='sudo -u koyo'
	fi
	koyo_user
	linux_git
	linux_incus
	linux_firewall
	koyo_ready
	incus_running

	exec $to env -i HOME="$home" USER=koyo LOGNAME=koyo SHELL="$shell" PATH="$PATH" \
		XDG_RUNTIME_DIR="/run/user/$uid" sh -c 'eval "$(printf %s "$0" | base64 -d)"' "$0" koyo
}

# Fetches Koyo, checks it and installs it in this user's home, has it keep running and joins this
# Mac's pool: run as koyo, by linux.
koyo_install() {
	artifact
	room "$bytes" "$HOME"
	root=$HOME/.local/share/koyo
	versions=$root/versions
	rm -rf "$versions"/*.partial
	build=$version-$commit
	if [ -d "$versions/$build" ]; then
		say "This build of Koyo $version is on $host already."
		folder=$versions/$build
	else
		command -v curl >/dev/null 2>&1 || fail "Koyo needs curl on $host to download itself."
		folder=$versions/$build.partial
		download=$folder/download.tar.gz
		mkdir -p "$folder"
		say "Downloading Koyo $version"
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
	"$root/current/koyo" remote on || exit 1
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
	say "Downloading Koyo $latest"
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

# Frozen (docs/cloud.md C2): a Mac stops before it, as Koyo's cloud is Linux servers alone.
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

case ${1:-} in
koyo) koyo_install ;;
*)
	say "Setting up Koyo on $host."
	system=$(uname -s)
	case $system in
	Linux) linux ;;
	Darwin) fail "$host is a Mac. Koyo's cloud runs on Linux servers." ;;
	*) fail "Koyo doesn't run on $system." ;;
	esac
	;;
esac
