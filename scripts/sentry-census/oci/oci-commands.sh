# census: user=root modes=native
# Every command of the OCI runtime in one container's life: create, start, state, exec, pause, resume,
# update, list, ps, kill, delete, under limits, masks, a seccomp profile and every kind of bind.
exec python3 /sentry/files/oci_drills.py commands
