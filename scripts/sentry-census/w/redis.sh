# census: compare=output
# Redis as user 1000: a server of its own on 127.0.0.1:22030, redis-benchmark against it (its rates
# are not printed; the counter and list it leaves are), 5,000 keys piped in, and a snapshot that a
# forked child writes (BGSAVE), checked by redis-check-rdb and by a restart that loads it back.
export LC_ALL=C
d=$(mktemp -d); pid=; trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; wait; rm -rf "$d"' EXIT
cli() { redis-cli -p 22030 "$@"; }
ready() { for _ in $(seq 150); do [ "$(cli ping 2>/dev/null)" = PONG ] && return 0; sleep 0.2; done; echo "redis did not start"; exit 1; }
redis-server --port 22030 --bind 127.0.0.1 --dir "$d" --save '' --appendonly no --logfile "$d/log" & pid=$!
ready; redis-benchmark -p 22030 -q -n 20000 -c 20 -t set,get,incr,lpush >/dev/null 2>&1; echo "benchmark rc=$?"
c=$(cli --scan --pattern 'counter*' | head -1); l=$(cli --scan --pattern 'mylist*' | head -1)
echo "counter: $(cli get "$c") list: $(cli llen "$l")"
seq 1 5000 | sed 's/.*/SET k& v&/' | cli --pipe | tail -1
echo "keys: $(cli dbsize) k4321: $(cli get k4321)"; sum=$(cli --scan | sort | md5sum)
echo "bgsave: $(cli bgsave)"
for _ in $(seq 300); do cli info persistence | grep -q '^rdb_bgsave_in_progress:0' && break; sleep 0.1; done
cli info persistence | grep -E '^rdb_last_bgsave_status:' | tr -d '\r'
redis-check-rdb "$d/dump.rdb" >"$d/check" 2>&1; echo "check rc=$? $(grep -c 'RDB looks OK' "$d/check")"
cli shutdown nosave; wait "$pid"; pid=
redis-server --port 22030 --bind 127.0.0.1 --dir "$d" --save '' --appendonly no --logfile "$d/log" & pid=$!
ready; echo "after restart keys: $(cli dbsize) k4321: $(cli get k4321)"; [ "$(cli --scan | sort | md5sum)" = "$sum" ] && echo "same keys: yes"
cli shutdown nosave; wait "$pid"; pid=
