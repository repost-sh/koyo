# What the test Koyo's log says, for perf-run and perf-scenes, which source this with `log` set
# to the log's path: its line count now, and the main thread's stalls (the `[koyo::stall]`
# lines, a turn of its run loop of 50 ms or more) logged after a line of it.

log_lines() { if [ -f "$log" ]; then wc -l < "$log" | tr -d ' '; else echo 0; fi; }

stalls_after() {
  [ -f "$log" ] || { echo "stalls n/a  worst_ms n/a (no $log)"; return; }
  tail -n "+$(($1 + 1))" "$log" | awk '
    /\[koyo::stall\]/ { n++; ms = $(NF - 1) + 0; if (ms > worst) worst = ms }
    END { printf "stalls %d  worst_ms %d\n", n, worst }'
}
