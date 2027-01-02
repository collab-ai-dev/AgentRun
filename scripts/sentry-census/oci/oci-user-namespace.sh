# census: user=root modes=native
# Containers in user namespaces: a new one, a joined one, a pod's; what is refused; binds that map owners.
exec python3 /sentry/files/oci_drills.py user-namespace
