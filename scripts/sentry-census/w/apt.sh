# census: user=root net=yes
# apt-get and dpkg as root through the guest's proxy: an update of the package lists, an install of
# jq (used once), dpkg queries of what it recorded, then a purge of exactly the packages the install
# added, after which jq is gone and the guest holds what it held before. Each step is checked (set -e).
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive LC_ALL=C
pkgs() { dpkg-query -W -f '${db:Status-Status} ${Package}\n' | sed -n 's/^installed //p' | sort; }
before=$(pkgs); apt-get -qq -o Acquire::Retries=3 update
apt-get -qq -y -o Acquire::Retries=3 install --no-install-recommends jq >/dev/null
test "$(echo '{"a": [1, 2, 3]}' | jq -c '.a | add')" = 6; dpkg -s jq | grep '^Status: install ok installed' >/dev/null
dpkg -L jq | grep -x /usr/bin/jq >/dev/null; dpkg -S /usr/bin/jq | grep '^jq: ' >/dev/null; test -n "$(dpkg-query -W -f '${Version}' jq)"
added=$(comm -13 <(echo "$before") <(pkgs)); echo "$added" | grep -x jq >/dev/null
apt-get -qq -y purge $added >/dev/null; test ! -e /usr/bin/jq; test "$(pkgs)" = "$before"; dpkg --audit
