"""What a script/perf-sample table says per role: the app, the browser engine's helpers, the
terminal daemon and the agent host, each with its CPU, wakeups (context switches) a second and
memory footprint, and the whole.

    python3 -I perf-roles.py <table.tsv> <app pid> [<label>]

Prints one line a role and appends them to the table's folder's roles.tsv.
"""
import os
import subprocess
import sys

ROLES = ("app", "engine", "daemon", "agent-host", "other")


def role(pid, app):
    if pid == app:
        return "app"
    try:
        command = subprocess.run(["ps", "-o", "command=", "-p", pid],
                                 capture_output=True, text=True, check=False).stdout
    except OSError:
        command = ""
    if "Koyo Browser Host Helper" in command:
        return "engine"
    if " termd" in command or command.rstrip().endswith("termd"):
        return "daemon"
    if "koyo-agent-host" in command:
        return "agent-host"
    return "other"


def main():
    table, app = sys.argv[1], sys.argv[2]
    label = sys.argv[3] if len(sys.argv) > 3 else os.path.basename(table)
    sums = {name: [0.0, 0.0, 0.0, 0] for name in ROLES}
    with open(table) as rows:
        next(rows)
        for line in rows:
            cells = line.rstrip("\n").split("\t")
            if len(cells) < 9 or cells[1] == "total":
                continue
            total = sums[role(cells[1], app)]
            total[0] += float(cells[4])
            total[1] += float(cells[6])
            total[2] += float(cells[8])
            total[3] += 1
    rows = [(name, *sums[name]) for name in ROLES if sums[name][3]]
    out = os.path.join(os.path.dirname(table), "roles.tsv")
    fresh = not os.path.exists(out)
    with open(out, "a") as kept:
        if fresh:
            kept.write("label\trole\tprocesses\tcpu_pct\twakeups_per_s\tfootprint_mib\n")
        for name, cpu, csw, mib, count in rows:
            kept.write(f"{label}\t{name}\t{count}\t{cpu:.1f}\t{csw:.1f}\t{mib:.1f}\n")
    for name, cpu, csw, mib, count in rows:
        print(f"{label:<28} {name:<11} {count:>4} procs  {cpu:>6.1f}% cpu  {csw:>8.1f} wakeups/s  {mib:>8.1f} MiB")


main()
