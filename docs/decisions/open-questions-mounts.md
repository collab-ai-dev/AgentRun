# Open questions: mounts and toolkits

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps that live mounts, toolkits and exports met once the node carried them through captures, restarts and moves, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [node/mounts.md](../node/mounts.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while asking the capture rules at every capture

### What becomes of an expired sandbox that its mounts keep from pausing

[lifecycle/pause-resume.md](../lifecycle/pause-resume.md#a-nodes-own-pause) said that an own pause never ends the
sandbox and is tried again without end, and [node/mounts.md](../node/mounts.md#captures) that a create refuses an
expiry whose pause the mounts' policy forbids. The engine asked every capture as a pause by a user, so the create
accepted it, the expiry's pause was refused at each sweep, and the sandbox ran on past its time until somebody killed
it. **Reading taken**:

- **Refused where it is asked.** The create, the take and a change of the lifecycle name the captures with no user
  present, and the policy answers for each: the API server before placement, the node before any side effect.
- **A last step.** A pause that the sandbox's own mounts refuse at its expiry ends the sandbox: at once where the policy
  never allows it, and 10 minutes after the deadline where a process holds a mount. The tenant loses the state of a
  sandbox whose time was over; the other choice gives a sandbox no end. A failure of the host is still tried again
  without end: the tenant can do nothing about it.
- **A snapshot holds no live mount.** Under `remount_on_resume` a snapshot kept the parent's NFS mounts, and each fork
  child hung on a server it could not reach. Refusing every fork and snapshot of such a sandbox was the other choice:
  the strict unmount that `detach_on_pause` has already costs a refusal only where a process holds the volume.

## Found while bringing an image to every start

### What a missing image costs a running sandbox

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md) let the egress worker refuse an admission that names an image
it was not given. The node logged the refusal, and the sandbox ran on without DNS, TCP and live mounts because one toolkit's
file was gone. **Reading taken**: the worker serves the admission and answers I/O errors under that entry alone.

- **A start is refused, a run is not.** Before a guest runs, the node holds each image or refuses the start, so the entry of a
  new run is whole. Only a run that goes on can meet a lost one.
- **Descriptors are not kept.** The control process could keep each image open for as long as an admission names it, and a file
  removed by hand would do no harm until the process ends. It would hold a descriptor for each image in use to answer a fault
  that only an operator makes; the entry marked lost was taken.
- **Not mended in place.** The node does not fetch the image for a run that goes on: the next resume or export brings it.

### Whether an image is flushed

A flush after each fetch makes a create wait for the host's disk. **Reading taken**: no flush, and each image read again after a
new boot of the host, in the background, or by the first start that needs it.
