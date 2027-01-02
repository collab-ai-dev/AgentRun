# census: user=root modes=native
# Four containers at their memory limit: the sentry ends the processes that take too much, and the guest's
# kernel ends none.
exec python3 /sentry/files/oci_drills.py memory-limit
