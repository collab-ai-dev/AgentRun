# census: compare=output
# Mosquitto as user 1000: a broker of its own on 127.0.0.1:22050 with an unbounded queue
# (max_queued_messages 0), one durable QoS 1 subscriber and one publisher of 2,000 messages, twice:
# first all queued while the subscriber is away and read back after, then read while they are sent.
# Each line is a count, a sum or a verdict.
export LC_ALL=C
d=$(mktemp -d); pid=; trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; wait; rm -rf "$d"' EXIT
printf 'listener 22050 127.0.0.1\nallow_anonymous true\nmax_queued_messages 0\npersistence false\nlog_dest stderr\n' > "$d/m.conf"
mosquitto -c "$d/m.conf" 2>"$d/log" & pid=$!
for _ in $(seq 100); do mosquitto_pub -h 127.0.0.1 -p 22050 -t census/ping -m x 2>/dev/null && break; sleep 0.1; done
sub() { mosquitto_sub -h 127.0.0.1 -p 22050 -i census-sub -c -q 1 -t census/t "$@"; }
sub -E; echo "subscribed rc=$?"
seq 1 2000 | mosquitto_pub -h 127.0.0.1 -p 22050 -i census-pub -q 1 -t census/t -l; echo "queued publish rc=$?"
sub -C 2000 -W 120 > "$d/queued"; echo "queued read rc=$?"
awk '{s += $1} END {print "queued: " NR " messages, sum " s}' "$d/queued"; echo "queued distinct: $(sort -u "$d/queued" | wc -l)"
sub -C 2000 -W 120 > "$d/live" & spid=$!
seq 2001 4000 | mosquitto_pub -h 127.0.0.1 -p 22050 -i census-pub -q 1 -t census/t -l; echo "live publish rc=$?"
wait "$spid"; echo "live read rc=$?"
awk '{s += $1} END {print "live: " NR " messages, sum " s}' "$d/live"; echo "live distinct: $(sort -u "$d/live" | wc -l)"
kill "$pid"; wait "$pid"; echo "broker stop rc=$?"; pid=
