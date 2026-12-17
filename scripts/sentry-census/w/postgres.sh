# census: compare=output
# PostgreSQL as user 1000: a cluster of its own (initdb into a private directory, its socket there,
# TCP on 127.0.0.1:22010), pgbench, and SQL whose answers are checked: a digest of every row after an
# update, and the same digest after a restart, which reads the table back from its files. Each line
# is a count, a digest or a verdict.
export LC_ALL=C
bin=$(ls -d /usr/lib/postgresql/*/bin | sort -V | tail -1)
d=$(mktemp -d); pid=; trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; wait; rm -rf "$d"' EXIT
ready() { for _ in $(seq 150); do "$bin/pg_isready" -q -h "$d" -p 22010 && return 0; sleep 0.2; done; echo "postgres did not start"; tail -5 "$d/log"; exit 1; }
sql() { "$bin/psql" -X -q -A -t -v ON_ERROR_STOP=1 -h "$d" -p 22010 -U census -d census -c "$1"; }
"$bin/initdb" -D "$d/data" -U census -A trust -E UTF8 --locale=C --no-sync >/dev/null || exit 1
"$bin/postgres" -D "$d/data" -k "$d" -p 22010 -h 127.0.0.1 -c synchronous_commit=off >>"$d/log" 2>&1 & pid=$!
ready; "$bin/createdb" -h "$d" -p 22010 -U census census || exit 1
"$bin/pgbench" -q -i -s 2 -h 127.0.0.1 -p 22010 -U census census >/dev/null 2>&1 || exit 1
"$bin/pgbench" -n -c 4 -j 2 -t 250 -h 127.0.0.1 -p 22010 -U census census >"$d/bench" 2>&1; echo "pgbench rc=$?"
grep -E '^number of (transactions actually processed|failed transactions):' "$d/bench" | sed 's/ (.*//'
echo "history rows: $(sql 'select count(*) from pgbench_history')"
echo "balances agree: $(sql 'select (select sum(abalance) from pgbench_accounts) = (select sum(bbalance) from pgbench_branches) and (select sum(abalance) from pgbench_accounts) = (select sum(tbalance) from pgbench_tellers)')"
sql "create table t (id int primary key, name text, v bigint); insert into t select g, md5(g::text), g * 7 from generate_series(1, 20000) g"
sql "update t set v = v + 1, name = upper(name) where id % 3 = 0"; sql "delete from t where id % 1000 = 0"
sql "begin; delete from t; rollback"; echo "rows after a rolled back delete: $(sql 'select count(*) from t')"
digest="select count(*) || ' ' || md5(string_agg(id || ':' || name || ':' || v, ',' order by id)) || ' ' || sum(v) from t"
echo "after update: $(sql "$digest")"; before=$(sql "$digest")
kill -INT "$pid"; wait "$pid"; echo "fast shutdown rc=$?"; pid=
"$bin/postgres" -D "$d/data" -k "$d" -p 22010 -h 127.0.0.1 >>"$d/log" 2>&1 & pid=$!
ready; after=$(sql "$digest"); echo "after restart: $after"; [ "$after" = "$before" ] && echo "restart kept every row: yes"
echo "index check: $(sql "set enable_seqscan = off; select count(*) from t where id between 100 and 2000")"
sql "vacuum analyze t"; sql checkpoint; echo "after vacuum: $(sql "$digest")"
kill -INT "$pid"; wait "$pid"; echo "fast shutdown rc=$?"; pid=
