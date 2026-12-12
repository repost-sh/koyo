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
# Docker is Debian's, installed as it was tried in a container of the profile koyo, and starts
# with each container, so a project's services run as the images its compose files name. Its
# socket is koyo's group's: every process Koyo starts in a container is an Incus exec as koyo's
# uid and gid, which carries no other group, so koyo in the group docker would reach nothing.
#
# Compose and buildx are Docker's own releases, the docker command's plugins for every user, in
# place of Debian's, each checked against the hash its release publishes for the container's
# processor, a mismatch saying which file: Debian 13's Compose 2.26 says nothing of its progress a
# program can read, where Compose's --progress json says how many bytes of each layer a pull has
# fetched of all it will (docs/cloud.md 6.1); and Compose 5 builds a service's image through
# buildx 0.17 or later, which Debian's 0.13 isn't.
set -eu
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install --yes --no-install-recommends ca-certificates curl git locales sudo xz-utils
apt-get install --yes docker.io docker-buildx-
case $(dpkg --print-architecture) in
amd64)
  compose=x86_64 compose_sum=cf2713394ca63900da5d00e0be12045634cea93a504e1ab2f2ae24eed7f2d359
  buildx=amd64 buildx_sum=903090816da68f8bc1a2ff5346dd163a5adacfce4548d003c75df42cd47a9bf4
  ;;
arm64)
  compose=aarch64 compose_sum=e169103deb35aa6633a78eca0a2a0658275d573dd689a33c839c71badfa00cce
  buildx=arm64 buildx_sum=05c88e0f9152825e609a1cdb391faf14d5f94d23d071eaecb87bae69d98da8b8
  ;;
esac
curl --fail --silent --show-error --location --output /tmp/docker-compose "https://github.com/docker/compose/releases/download/v5.8.1/docker-compose-linux-$compose"
echo "$compose_sum  /tmp/docker-compose" | sha256sum --check --quiet >&2
curl --fail --silent --show-error --location --output /tmp/docker-buildx "https://github.com/docker/buildx/releases/download/v0.39.1/buildx-v0.39.1.linux-$buildx"
echo "$buildx_sum  /tmp/docker-buildx" | sha256sum --check --quiet >&2
install -D --mode=0755 /tmp/docker-compose /usr/local/lib/docker/cli-plugins/docker-compose
install -D --mode=0755 /tmp/docker-buildx /usr/local/lib/docker/cli-plugins/docker-buildx
rm /tmp/docker-compose /tmp/docker-buildx
docker compose version
docker buildx version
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
echo '8388dfd4d3c3a0c2dc79f764d453eafcc244255f47c93c1958f4775af22f0353  /tmp/install-nix' | sha256sum --check --quiet >&2
su --login koyo --command 'sh /tmp/install-nix --no-daemon --no-channel-add'
rm /tmp/install-nix
su --login koyo --command 'nix --version'
apt-get clean
rm -rf /var/lib/apt/lists/*
