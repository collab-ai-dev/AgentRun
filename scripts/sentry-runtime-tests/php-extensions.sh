#!/usr/bin/env bash
# A build step of the PHP image: the image's PHP source tree rebuilt in place with the everyday
# extensions the suite's tests load, with FPM, and with the MariaDB and PostgreSQL servers that
# services.sh starts beside the suite. Without them thousands of tests skip for a missing extension.
set -euo pipefail
export LC_ALL=C

usage() {
  echo "usage: php-extensions.sh (a build step of the PHP image; no arguments)" >&2
  exit 2
}
(($# == 0)) || usage

EXTENSIONS="bcmath bz2 calendar curl dba enchant exif ffi ftp gd gettext gmp intl ldap mbstring mysqli
openssl pcntl pdo_mysql pdo_pgsql pgsql readline shmop soap sockets sodium sysvmsg sysvsem sysvshm tidy
xsl zend_test zip zlib"

trees=(/root/php-*/)
((${#trees[@]} == 1)) && [[ -d ${trees[0]} ]] || {
  echo "php-extensions: want exactly one /root/php-*/ tree, found: ${trees[*]}" >&2
  exit 1
}
cd "${trees[0]}"

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends \
  autoconf bison re2c pkg-config make gcc g++ \
  libargon2-dev libbz2-dev libcurl4-openssl-dev libenchant-2-dev libffi-dev libfreetype-dev libgmp-dev \
  libicu-dev libjpeg-dev libldap2-dev libonig-dev libpng-dev libpq-dev libreadline-dev libsodium-dev \
  libsqlite3-dev libssl-dev libtidy-dev libwebp-dev libxml2-dev libxslt1-dev libzip-dev zlib1g-dev \
  mariadb-server mariadb-client postgresql postgresql-client
rm -rf /var/lib/apt/lists/*

make distclean > /dev/null 2>&1 || true
./configure \
  --enable-bcmath --enable-calendar --enable-dba --enable-exif --enable-fpm --enable-ftp --enable-gd \
  --enable-intl --enable-mbstring --enable-pcntl --enable-shmop --enable-soap --enable-sockets \
  --enable-sysvmsg --enable-sysvsem --enable-sysvshm --enable-zend-test --enable-dl-test=shared \
  --with-bz2 --with-curl --with-enchant --with-ffi --with-freetype --with-gettext --with-gmp --with-jpeg \
  --with-ldap --with-mhash --with-mysqli --with-openssl --with-password-argon2 --with-pdo-mysql \
  --with-pdo-pgsql --with-pgsql --with-readline --with-sodium --with-tidy --with-webp --with-xsl \
  --with-zip --with-zlib
make -j"$(nproc)"

loaded=$(sapi/cli/php -m | tr '[:upper:]' '[:lower:]')
missing=()
for e in $EXTENSIONS; do
  grep -qx "$e" <<< "$loaded" || missing+=("$e")
done
((${#missing[@]} == 0)) || { echo "php-extensions: not loaded: ${missing[*]}" >&2; exit 1; }
[[ -x sapi/fpm/php-fpm ]] || { echo "php-extensions: no sapi/fpm/php-fpm" >&2; exit 1; }
command -v mariadbd > /dev/null || { echo "php-extensions: no mariadbd" >&2; exit 1; }
ls /usr/lib/postgresql/*/bin/pg_ctl > /dev/null 2>&1 || { echo "php-extensions: no pg_ctl" >&2; exit 1; }
echo "php-extensions: $(wc -w <<< "$EXTENSIONS") extensions load, php-fpm, mariadbd and pg_ctl are in place"
