# census: user=root compare=output
# The answers of abi-probe.sh, beside this script, as root: a call that root could use to change
# the guest takes arguments that change nothing, and root's clock_settime takes an invalid time.
exec /bin/bash "$(dirname "$0")/abi-probe.sh"
