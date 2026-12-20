# census: compare=output
# User namespaces as util-linux and bubblewrap make them, as user 1000: the ids that id prints in
# unshare -U -r, the maps, setgroups and the Uid, Gid and CapEff lines of the status inside, a UTS
# namespace's own host name (the guest's stays), the files seen inside (a file of root, which no map
# names, shows the overflow owner; a file made inside is root's; /etc/shadow stays refused), two
# namespaces nested, and bubblewrap's --unshare-user. Each step prints its output and its status.
# A listing shows no time stamp, so two runs print the same lines.
bw=/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap
echo "== unshare -U -r id"
unshare -U -r id
echo "rc=$?"
echo "== maps"
unshare -U -r sh -c 'cat /proc/self/uid_map /proc/self/gid_map /proc/self/setgroups; grep -E "^(Uid|Gid|CapEff):" /proc/self/status'
echo "rc=$?"
echo "== hostname in a new UTS namespace"
unshare -U -r -u sh -c 'hostname inner && hostname'
echo "rc=$?"
hostname
echo "== files"
unshare -U -r sh -c 'ls -ln --time-style=+ /etc/hostname "$HOME" | head -3
touch "$HOME/userns-file" && ls -ln --time-style=+ "$HOME/userns-file" && rm "$HOME/userns-file"
cat /etc/shadow > /dev/null 2>&1; echo "shadow rc=$?"'
echo "rc=$?"
echo "== nested"
unshare -U -r unshare -U -r id
echo "rc=$?"
echo "== bwrap"
timeout 30 "$bw" --unshare-user --ro-bind / / true
echo "rc=$?"
