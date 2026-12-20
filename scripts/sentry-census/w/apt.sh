# census: user=root net=yes
# apt-get and dpkg as root through the guest's proxy: an update of the package lists, an install of
# jq, three queries of what dpkg recorded (its status line, jq's version, the first paths it
# installed), then a removal of jq alone. Its dependencies stay installed, so a run right after
# another installs jq alone. The first failing step ends the workload with its status (set -e).
set -e
apt-get update -q >/dev/null
apt-get install -y -q --no-install-recommends jq >/dev/null
dpkg -l jq | tail -n 1
jq --version
dpkg -L jq | head -n 3
apt-get remove -y -q jq >/dev/null
