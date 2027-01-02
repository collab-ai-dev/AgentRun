# census: user=root modes=native
# What a create that did not finish leaves: killed at its cgroup, killed once its sentry runs, killed before
# it recorded the sentry, a directory with no record. And a kill beside the delete of a paused container.
exec python3 /sentry/files/oci_drills.py unfinished-create
