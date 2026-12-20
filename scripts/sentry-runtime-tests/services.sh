#!/usr/bin/env bash
# The servers a runtime suite's tests reach over the guest's loopback, started natively before the
# runner, in both modes. Only PHP has any: MariaDB on 127.0.0.1:3306 (root/root, database test) and
# PostgreSQL on 127.0.0.1:5432 (postgres/postgres, database test). A server that does not answer
# fails this script, so the runner never starts and the run ends with status 5.
set -euo pipefail
export LC_ALL=C

usage() {
  echo "usage: services.sh (inside a runtime guest; no arguments)" >&2
  exit 2
}
(($# == 0)) || usage

NAME=$(cat /etc/sentry-runtime/name 2> /dev/null || true)
[[ $NAME == php* ]] || { echo "services: none for $NAME"; exit 0; }

# wait_for WHAT COMMAND...: up to 120 tries, 0.5 s apart.
wait_for() {
  local what=$1 i
  shift
  for ((i = 0; i < 120; i++)); do
    if "$@" > /dev/null 2>&1; then
      return 0
    fi
    sleep 0.5
  done
  echo "services: $what does not answer" >&2
  exit 1
}

PG_CTL=$(ls /usr/lib/postgresql/*/bin/pg_ctl 2> /dev/null | sort -V | tail -n 1) || PG_CTL=""
if ! command -v mariadbd > /dev/null || [[ -z $PG_CTL ]]; then
  echo "services: this image has no mariadbd or no pg_ctl; the database tests will skip"
  exit 0
fi

# MariaDB: ready once a query over its socket answers.
SOCK=/run/mysqld/mysqld.sock
LOG=/var/log/mysql/runtime-tests.err
mkdir -p /run/mysqld /var/log/mysql
chown mysql:mysql /run/mysqld /var/log/mysql
if [[ ! -d /var/lib/mysql/mysql ]]; then
  mariadb-install-db --user=mysql --datadir=/var/lib/mysql >> "$LOG" 2>&1
fi
setsid mariadbd --user=mysql --datadir=/var/lib/mysql --log-error="$LOG" --bind-address=127.0.0.1 --port=3306 \
  --socket="$SOCK" --max-connections=1000 --skip-log-bin --innodb-flush-log-at-trx-commit=0 \
  >> "$LOG" 2>&1 < /dev/null &
wait_for "MariaDB on its socket $SOCK" mariadb --socket="$SOCK" -uroot -e 'SELECT 1'
mariadb --socket="$SOCK" -uroot <<'SQL'
CREATE DATABASE IF NOT EXISTS test;
ALTER USER 'root'@'localhost' IDENTIFIED VIA mysql_native_password USING PASSWORD('root') OR unix_socket;
CREATE USER IF NOT EXISTS 'root'@'127.0.0.1' IDENTIFIED BY 'root';
GRANT ALL PRIVILEGES ON *.* TO 'root'@'127.0.0.1' WITH GRANT OPTION;
FLUSH PRIVILEGES;
SQL
wait_for "MariaDB on 127.0.0.1:3306" mariadb -h127.0.0.1 -P3306 -uroot -proot -e 'SELECT 1' test
echo "services: MariaDB answers on 127.0.0.1:3306"

# PostgreSQL: the newest version the image holds.
VERSION=$(ls /etc/postgresql 2> /dev/null | sort -V | tail -n 1) || VERSION=""
[[ -n $VERSION && -d /etc/postgresql/$VERSION/main ]] || { echo "services: no PostgreSQL cluster under /etc/postgresql" >&2; exit 1; }
CONF=/etc/postgresql/$VERSION/main
PG_CTL=/usr/lib/postgresql/$VERSION/bin/pg_ctl
cat > "$CONF/pg_hba.conf" <<'EOF'
local   all   all                  trust
host    all   all   127.0.0.1/32   scram-sha-256
host    all   all   ::1/128        scram-sha-256
EOF
mkdir -p /run/postgresql
chown postgres:postgres /run/postgresql
runuser -u postgres -- "$PG_CTL" -D "/var/lib/postgresql/$VERSION/main" -l /tmp/postgresql.log -w \
  -o "-c config_file=$CONF/postgresql.conf -c listen_addresses=127.0.0.1 -c max_connections=500 -c fsync=off -c synchronous_commit=off" \
  start
wait_for "PostgreSQL's socket" runuser -u postgres -- psql -tAc 'SELECT 1'
runuser -u postgres -- psql -q -c "ALTER USER postgres PASSWORD 'postgres'"
exists=$(runuser -u postgres -- psql -tAc "SELECT 1 FROM pg_database WHERE datname = 'test'")
[[ $exists == 1 ]] || runuser -u postgres -- createdb test
wait_for "PostgreSQL on 127.0.0.1:5432" env PGPASSWORD=postgres psql -h 127.0.0.1 -p 5432 -U postgres -d test -tAc 'SELECT 1'
echo "services: PostgreSQL $VERSION answers on 127.0.0.1:5432"
