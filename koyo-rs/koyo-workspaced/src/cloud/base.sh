# The base every container of Koyo's on a server is made from (docs/cloud.md 3.1): run as root,
# through Incus, in a new container of Incus's Debian 13 image, which is then stopped and its
# snapshot kept. Its digest names the base, so a change here makes a new one.
#
# Nix is installed for the user koyo alone (single-user), in /nix, owned by koyo, by its release's
# installer checked against the hash the release publishes, which checks what it downloads in
# turn. Every process Koyo starts in a container runs as koyo (3.3), so no daemon has to run in
# the container for Nix to work, and a container copied from the snapshot has none to start.
# Its build sandbox is off: an unprivileged container can't mount the /proc the sandbox needs
# without nesting, and the container is already what isolates a worktree's builds (12,
# unverified).
#
# Docker and Compose are Debian's, installed as they were tried in a container of the profile
# koyo, and Docker starts with each container, so a project's services run as the images its
# compose files name. Its socket is koyo's group's: every process Koyo starts in a container is
# an Incus exec as koyo's uid and gid, which carries no other group, so koyo in the group docker
# would reach nothing.
set -eu
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install --yes --no-install-recommends ca-certificates curl git locales sudo xz-utils
apt-get install --yes docker.io docker-compose
sed -i 's/^# *\(en_US.UTF-8 UTF-8\)$/\1/' /etc/locale.gen
locale-gen
update-locale LANG=en_US.UTF-8
groupadd --gid 1000 koyo
useradd --uid 1000 --gid 1000 --create-home --home-dir /home/koyo --shell /bin/bash koyo
echo 'koyo ALL=(ALL:ALL) NOPASSWD: ALL' >/etc/sudoers.d/koyo
chmod 0440 /etc/sudoers.d/koyo
mkdir -p /etc/systemd/system/docker.socket.d
printf '%s\n' '[Socket]' 'SocketGroup=koyo' >/etc/systemd/system/docker.socket.d/koyo.conf
systemctl enable docker.service docker.socket
# Every login shell loads Koyo's profile, which Koyo writes in the home each time the container
# starts: the project's environment, and Koyo's copies of the harnesses (docs/cloud.md 3.5).
echo '[ -r "$HOME/.koyo/profile" ] && . "$HOME/.koyo/profile"' >/etc/profile.d/koyo.sh
# The worktree's checkout and the container's own repository of the project (3.2).
install -d -o koyo -g koyo /var/lib/koyo /var/lib/koyo/work
mkdir -p /etc/nix
printf '%s\n' 'experimental-features = nix-command flakes' 'sandbox = false' >/etc/nix/nix.conf
install --directory --mode=0755 --owner=koyo --group=koyo /nix
su --login koyo --command 'curl --fail --silent --show-error --location --output /tmp/install-nix https://releases.nixos.org/nix/nix-2.36.0/install'
echo '8388dfd4d3c3a0c2dc79f764d453eafcc244255f47c93c1958f4775af22f0353  /tmp/install-nix' | sha256sum --check --quiet
su --login koyo --command 'sh /tmp/install-nix --no-daemon --no-channel-add'
rm /tmp/install-nix
su --login koyo --command 'nix --version'
apt-get clean
rm -rf /var/lib/apt/lists/*
