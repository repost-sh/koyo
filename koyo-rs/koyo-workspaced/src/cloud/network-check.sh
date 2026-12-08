# The network check (docs/cloud.md 3.1): run as root, through Incus, in a new container of
# Incus's Debian 13 image on Koyo's bridge. It proves the container gets an IPv4 address from
# the host, resolves a name through it, and connects out over HTTPS, and says which it couldn't
# by its exit status: 3, 4 or 5. A host firewall that drops the container's DHCP and DNS
# requests to the host stops it at the first or the second (F02). A failure of curl's that isn't
# the network's, a certificate it can't check say, exits 1, curl's words on standard error.
tries=0
until ip -4 -o address show dev eth0 scope global | grep -q inet; do
  tries=$((tries + 1))
  [ "$tries" -le 30 ] || exit 3
  sleep 1
done
timeout 20 getent hosts deb.debian.org >/dev/null || exit 4
curl --fail --silent --show-error --max-time 30 --output /dev/null https://deb.debian.org/
case $? in
  0) ;;
  6 | 7 | 28 | 35 | 56) exit 5 ;;
  *) exit 1 ;;
esac
