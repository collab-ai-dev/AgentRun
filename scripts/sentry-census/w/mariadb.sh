# census: compare=output
# MariaDB as user 1000: a server of its own (mariadb-install-db into a private directory, its socket
# there, TCP on 127.0.0.1:3307) with InnoDB, and SQL whose answers are checked: 10,000 rows from a
# recursive CTE, a rolled back delete, an index added over the full table, optimize, and a digest of
# every row after an update, then the same digest after a restart, which reads the table back from
# its files. The server is the shell's own job; the trap shuts it down, else kills it.
set -e
d=$(mktemp -d)
trap 'mariadb-admin --no-defaults -S "$d/sock" -u root shutdown >/dev/null 2>&1 || kill $(jobs -p) 2>/dev/null; wait; cd /; rm -rf "$d"' EXIT
mariadb-install-db --no-defaults --datadir="$d/data" --auth-root-authentication-method=normal --skip-test-db >"$d/install.log" 2>&1
ready() {
  for _ in $(seq 1 120); do
    mariadb-admin --no-defaults -S "$d/sock" -u root ping >/dev/null 2>&1 && return 0
    sleep 0.5
  done
  echo "mariadb never answered"
  tail -n 30 "$d/err.log" "$d/server.log" 2>/dev/null || true
  exit 1
}
sql() { mariadb --no-defaults -S "$d/sock" -u root -N -B; }
digest="set session group_concat_max_len = 4194304;
select md5(group_concat(concat(id, ':', v) order by id separator ',')) from census.t;"
mariadbd --no-defaults --datadir="$d/data" --socket="$d/sock" --port=3307 --bind-address=127.0.0.1 \
  --pid-file="$d/pid" --innodb-buffer-pool-size=64M --log-error="$d/err.log" >"$d/server.log" 2>&1 &
ready
sql <<'SQL'
create database census;
use census;
set session max_recursive_iterations = 20000;
create table t (id int primary key, v varchar(64)) engine=InnoDB;
insert into t (id, v)
  with recursive s (n) as (select 1 union all select n + 1 from s where n < 10000) select n, md5(n) from s;
select count(*), sum(id) from t;
start transaction;
delete from t;
rollback;
select count(*) from t;
alter table t add index (v);
optimize table t;
select engine from information_schema.tables where table_schema = 'census';
update t set v = md5(v) where id % 3 = 0;
SQL
sql <<<"$digest"
mariadb-admin --no-defaults -S "$d/sock" -u root shutdown
wait
mariadbd --no-defaults --datadir="$d/data" --socket="$d/sock" --port=3307 --bind-address=127.0.0.1 \
  --pid-file="$d/pid" --innodb-buffer-pool-size=64M --log-error="$d/err.log" >"$d/server.log" 2>&1 &
ready
sql <<<"$digest"
