# census: user=root modes=native
# A pod of the container runtime interface: containerd, its runc shim with the OCI runtime as its binary, and
# crictl as the pod's manager. It needs the archive of build-oci-drill-assets.sh (run.sh --oci-assets),
# and no registry.
exec python3 /sentry/files/oci_drills.py cri-pod
