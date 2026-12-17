# census: user=root modes=sentry
# The dispatch fuzzer as root in the sentry (natively it would fuzz the guest's own kernel): random
# calls with adversarial arguments, one child at a time, for CENSUS_FUZZ_SECONDS (120 when unset).
# The seed is CENSUS_FUZZ_SEED, else the time, and is printed first: a run is replayed by a copy of
# this script with the seed written in. The status is the fuzzer's, nonzero when a child outlived
# its kill.
seed=${CENSUS_FUZZ_SEED:-$(date +%s)}
echo "fuzz: seed $seed"
exec /sentry/agentrun-sentry-fuzz --seconds "${CENSUS_FUZZ_SECONDS:-120}" --seed "$seed"
