# census: compare=output
# Mosquitto as user 1000: a broker of its own on 127.0.0.1:18830 with an unbounded queue
# (max_queued_messages 0, where the default of 1,000 drops a publisher's 2,000), one clean-session
# QoS 1 subscriber and one publisher of 2,000 messages, which starts once the broker has logged the
# subscription. It prints the count of messages read and their sum.
set -e
d=$(mktemp -d)
printf '%s\n' 'listener 18830 127.0.0.1' 'allow_anonymous true' 'persistence false' \
    'max_queued_messages 0' 'log_type error' 'log_type subscribe' > "$d/conf"
mosquitto -c "$d/conf" > "$d/log" 2>&1 &
trap '{ kill %1 2>/dev/null || :; }; wait; rm -rf "$d"' EXIT
for _ in $(seq 100); do mosquitto_pub -p 18830 -t ping -m x 2>/dev/null && break; sleep 0.1; done
mosquitto_sub -p 18830 -t census/t -q 1 -C 2000 -W 120 > "$d/got" &
sub=$!
for _ in $(seq 300); do grep -q census/t "$d/log" && break; sleep 0.1; done
seq 1 2000 | mosquitto_pub -p 18830 -t census/t -q 1 -l
wait "$sub"
wc -l < "$d/got"
awk '{s += $1} END {print s}' "$d/got"
