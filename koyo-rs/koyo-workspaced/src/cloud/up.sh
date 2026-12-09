# What Koyo runs as root in a container it started or found running, before anything else but
# the ask to say its system runs, once the container's own systemd has said it runs
# (koyo-ready.service, docs/cloud.md 3.3): it ends once the container is up, as that systemd
# says: its network online, eth0 with an IPv4 address from the host, then its system started,
# systemd-resolved, which answers its name lookups, among what started. Incus says a container runs once its init does, before either: a name looked up as
# the address comes can find no resolver yet. Neither wait can wait before systemd has set up
# /run/systemd, which is there once it has run koyo-ready.service. Exits 3 when no address came
# within 30 s, 2 when the system didn't finish starting within 2 minutes, saying how it stood.
/usr/lib/systemd/systemd-networkd-wait-online --interface=eth0 --ipv4 --timeout=30 --quiet || exit 3
state=$(timeout 120 systemctl is-system-running --wait)
case $state in
  running | degraded) ;;
  *)
    echo "systemd says the system is ${state:-still starting after 2 minutes}." >&2
    exit 2
    ;;
esac
