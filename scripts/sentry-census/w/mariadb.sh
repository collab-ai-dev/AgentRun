# census: compare=output
# MariaDB as user 1000: a server of its own (mariadb-install-db into a private directory, its socket
# there, TCP on 127.0.0.1:22020) with InnoDB, and SQL whose answers are checked: a digest of every
# row after an update, and the same digest after a restart, which reads the table back from its
# files. Each line is a count, a digest or a verdict.
export LC_ALL=C
d=$(mktemp -d); pid=; trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; wait; rm -rf "$d"' EXIT
opts=(--no-defaults --datadir="$d/data" --socket="$d/sock" --port=22020 --bind-address=127.0.0.1
  --skip-name-resolve --pid-file="$d/pid" --log-error="$d/err" --innodb-buffer-pool-size=64M)
ready() {
  for _ in $(seq 300); do mariadb-admin --no-defaults -S "$d/sock" -u root ping >/dev/null 2>&1 && return 0; sleep 0.2; done
  echo "mariadb did not start"; tail -5 "$d/err"; exit 1
}
sql() { mariadb --no-defaults -S "$d/sock" -u root -N -B census -e "$1"; }
mariadb-install-db --no-defaults --datadir="$d/data" --auth-root-authentication-method=normal \
  --skip-test-db --force >"$d/install" 2>&1 || { tail -5 "$d/install"; exit 1; }
mariadbd "${opts[@]}" >/dev/null 2>&1 & pid=$!
ready; mariadb --no-defaults -S "$d/sock" -u root -e 'create database census' || exit 1
sql "create table t (id int primary key, name varchar(64), v bigint, key (v)) engine=InnoDB"
sql "insert into t select seq, md5(seq), seq * 7 from seq_1_to_20000"; echo "rows: $(sql 'select count(*) from t')"
sql "update t set v = v + 1, name = upper(name) where id % 3 = 0; delete from t where id % 1000 = 0"
sql "start transaction; delete from t; rollback"; echo "rows after a rolled back delete: $(sql 'select count(*) from t')"
sql "create table u (id int primary key, n int) engine=InnoDB; insert into u select seq, seq % 7 from seq_1_to_5000"
echo "join: $(sql 'select count(*), sum(u.n) from t join u on u.id = t.id where t.v % 2 = 0')"
digest="set session group_concat_max_len = 67108864; select count(*), md5(group_concat(concat_ws(':', id, name, v) order by id separator ',')), sum(v) from t"
echo "after update: $(sql "$digest")"; before=$(sql "$digest")
mariadb-admin --no-defaults -S "$d/sock" -u root shutdown; wait "$pid"; echo "shutdown rc=$?"; pid=
mariadbd "${opts[@]}" --innodb-buffer-pool-load-at-startup=OFF >/dev/null 2>&1 & pid=$!
ready; after=$(sql "$digest"); echo "after restart: $after"; [ "$after" = "$before" ] && echo "restart kept every row: yes"
echo "index check: $(sql 'select count(*) from t force index (v) where v between 700 and 14000')"
sql "check table t" | cut -f3,4; sql "optimize table t" | cut -f3,4 | tail -1
echo "after optimize: $(sql "$digest")"
mariadb-admin --no-defaults -S "$d/sock" -u root shutdown; wait "$pid"; echo "shutdown rc=$?"; pid=
