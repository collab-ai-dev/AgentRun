# census: user=root modes=native
# Binds and working directories below links of the root, missing ones, and one that is a file. Then a kill
# and a delete beside a create that waits for a sentry which never answers.
exec python3 /sentry/files/oci_drills.py places
