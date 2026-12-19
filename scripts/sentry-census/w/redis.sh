# census: compare=output
# Redis as user 1000: a server of its own on 127.0.0.1:6380, redis-benchmark against it (only the
# count of its tests that report a rate is printed), 200 keys set one request at a time through
# redis-cli, a snapshot that a forked child writes (BGSAVE), and a reload of the data set inside the
# running server (DEBUG RELOAD: a save and a load in the server's own process). The debug command is
# enabled for local connections, which is all this server takes.
set -e
d=$(mktemp -d)
redis-server --port 6380 --bind 127.0.0.1 --dir "$d" --dbfilename dump.rdb --save "" --daemonize no \
  --enable-debug-command local --logfile "$d/log" &
trap 'redis-cli -p 6380 shutdown nosave > /dev/null 2>&1 || kill %1 2> /dev/null; wait; rm -rf "$d"' EXIT
for _ in $(seq 100); do
  redis-cli -p 6380 ping > /dev/null 2>&1 && break
  sleep 0.2
done
redis-benchmark -p 6380 -q -n 20000 -c 20 -t set,get,lpush,lpop,incr > "$d/bench" 2>&1
grep -c 'requests per second' "$d/bench"
for i in $(seq 1 200); do echo "SET k$i v$i"; done | redis-cli -p 6380 > /dev/null
redis-cli -p 6380 get k117
redis-cli -p 6380 dbsize
redis-cli -p 6380 bgsave > /dev/null
for _ in $(seq 100); do
  if redis-cli -p 6380 info persistence | grep -q '^rdb_bgsave_in_progress:0' && [ -s "$d/dump.rdb" ]; then break; fi
  sleep 0.2
done
redis-cli -p 6380 info persistence | grep '^rdb_last_bgsave_status:' | tr -d '\r'
redis-cli -p 6380 debug reload > /dev/null
redis-cli -p 6380 get k200
