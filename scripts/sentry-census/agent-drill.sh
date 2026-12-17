# census: user=root modes=native
# The guest agent's five drills that start the real sentry as the agent starts it. Each needs root,
# a guest kernel with the switcher and the sentry's binary, so the agent library's test binary marks
# them ignored; the final regression puts that test binary where the OCI runtime goes and runs this
# script as an extra workload. Each drill prints "=== <name>", its own drill lines and "status <n>";
# it passes when its status is 0 and its output holds DRILL PASSES. A drill that the binary does not
# list fails by name: run by an exact name it would run nothing and end with 0.
bin=/sentry/agentrun-sentry-oci
# An agent that does not run from the tools drive finds the sentry here; the drills that start a
# sentry themselves read the variable.
cp /sentry/agentrun-sentry /usr/bin/agentrun-sentry || exit 2
export AGENTRUN_SENTRY_DRILL_BINARY=/sentry/agentrun-sentry
failed=0
for name in \
  sentry::tests::a_dead_sentry_leaves_no_bind_and_no_control_directory \
  sentry::tests::a_sentry_that_closes_its_connection_is_ended_and_cleared \
  sentry::launch::tests::a_launch_into_the_sentry_keeps_its_oom_score_adj \
  sentry::tests::a_mount_reaches_the_sentry_below_the_bind_point_and_leaves_it_strictly \
  sentry::tests::a_tenant_with_no_root_runs_in_a_sentry_of_its_one_user_with_no_capability; do
  echo "=== $name"
  if ! "$bin" --list --ignored 2>/dev/null | grep -qxF "$name: test"; then
    echo "no such drill in the test binary"
    failed=1
    continue
  fi
  timeout 120 "$bin" --ignored --exact "$name" --nocapture >/tmp/drill.out 2>&1
  rc=$?
  grep -E '^drill:|DRILL PASSES|panicked|assert|left:|right:' /tmp/drill.out | cut -c1-300
  echo "status $rc"
  if [ "$rc" -ne 0 ] || ! grep -q 'DRILL PASSES' /tmp/drill.out; then failed=1; fi
done
# A drill's sentry outlives the test process that started it, as it outlives any launcher but
# process 1; the count is a report, and the leftovers end only after the last drill.
echo "sentries that the drills leave: $(ls -A /run/agentrun-sentry 2>/dev/null | wc -l)"
pkill -KILL -x agentrun-sentry
rm -f /usr/bin/agentrun-sentry
exit "$failed"
