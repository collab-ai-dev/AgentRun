# census: compare=output
# PostgreSQL as user 1000: a cluster of its own with durable writes (initdb and the server both sync,
# synchronous_commit on), its socket in a private directory that every client uses, pgbench, and SQL
# whose answers are checked: the counts of a table, a digest of every row after an update, and the
# same digest after a restart, which reads the table back from its files.
set -e
D=$(mktemp -d)
export PGHOST=$D PGPORT=5433
bin=$(ls -d /usr/lib/postgresql/*/bin | tail -n 1)
"$bin/initdb" -D "$D/data" -A trust -U user > "$D/initdb.log" 2>&1
"$bin/pg_ctl" -D "$D/data" -l "$D/server.log" -w -o "-k $D -p 5433 -c listen_addresses=localhost" start > /dev/null
trap '"$bin/pg_ctl" -D "$D/data" -m fast -w stop > /dev/null; rm -rf "$D"' EXIT
"$bin/createdb" census
"$bin/pgbench" -q -i -s 5 census > "$D/pgbench-init.log" 2>&1
"$bin/pgbench" -c 4 -j 2 -t 500 census 2>&1 | grep 'number of transactions actually processed'
"$bin/psql" -X -q -t -A census <<'SQL'
create table t (id int primary key, v text);
insert into t select g, md5(g::text) from generate_series(1, 10000) g;
select count(*), sum(id) from t;
begin;
delete from t;
rollback;
select count(*) from t;
create index on t (v);
vacuum analyze t;
select count(*) from pgbench_accounts;
SQL
digest="select md5(string_agg(id || ':' || v, ',' order by id)) from t"
"$bin/psql" -X -q -t -A census -c 'update t set v = md5(v) where id % 3 = 0' -c "$digest"
"$bin/pg_ctl" -D "$D/data" -m fast -w restart > /dev/null
"$bin/psql" -X -q -t -A census -c "$digest"
