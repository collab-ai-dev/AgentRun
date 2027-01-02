---
id: 307
title: "The sentry's rarely used socket features cannot be turned off for a sandbox"
type: feature
labels: [type/feature, area/sentry, area/security, priority/p2]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

A template cannot choose that its sandboxes do without multicast, urgent data, a choice of the congestion control, the receive time of a socket, or network namespaces. Each is open to every tenant, and each reaches code of the guest kernel that few programs need.

## Motivation

A feature that no program of a template uses is only a way into the guest kernel. An operator who knows the workload should be able to close it.

## Current behavior

- The options of a sentry's start (`crates/sentry/sentry/src/cli.rs`) and `sentry_options` of a template name none of them.
- The socket option table, the send and receive flags and the list of `ioctl` requests are fixed at the build, and the sentry's filter is made from them.
- `sendfile` and `splice` lend the pages of a file to a TCP socket. What a copy would cost a server of files was not measured.

## Proposed solution

- Start options `--no-multicast`, `--no-urgent-data`, `--no-congestion-control`, `--no-socket-timestamps`, `--no-network-namespaces` and `--network-namespaces-max N`, each with a field of `sentry_options`. All five features stay on by default: a template that finds its peers by multicast must go on working.
- A feature that is off answers as a kernel built without it: a join of a group `ENODEV`, a send or a connect to a group `ENETUNREACH`, urgent data `EOPNOTSUPP`, another congestion control `ENOENT`, `SIOCGSTAMP` `ENOTTY`, a network namespace `EINVAL`.
- The filter is built from the same switches, so a feature that is off is not in it.
- Measure a server of files of 1 KiB, 64 KiB and 1 MiB with `sendfile` as it is and as a copy. If the copy is cheap it replaces the pages, else it is a sixth switch.

## State

Built, with two options in place of six, since a list is shorter on a boot line:

- The sentry takes `--close LIST` with the names `multicast`, `urgent_data`, `congestion_control` and `socket_timestamps`, and `--network-namespaces-max N` from 0 to 64, where 0 makes none.
- `sentry_options` of a template has the fields `multicast`, `urgent_data`, `congestion_control`, `socket_timestamps` (true by default) and `network_namespaces_max` (64 by default).
- An option that only sets a field of a socket, such as the hop limit of a group, stays open: the runtimes of several languages set it at their start and would fail. The join and the send are refused.

Unit tests cover each link from the template to the filter. `scripts/sentry-acceptance.sh` has an option for each side: on 2027-01-02 its three runs passed on the x86_64 test host (Firecracker, nested KVM, no step failed). With the defaults (55 steps, and 64 with a user namespace for each sandbox) a program joins a group, sends to it, sends urgent data, chooses another congestion control and asks for the receive time, and a user makes a network namespace. With `--close-sockets --network-namespaces 0` (55 steps) the five calls answer `ENODEV`, `ENETUNREACH`, `EOPNOTSUPP`, `ENOENT` and `ENOPROTOOPT`, the namespace `EINVAL`, and every other step passes as before. The two criteria left are runs that take long.

## Alternatives considered

Off by default: it would break templates that work today, and nothing tells their owners why.

## Acceptance criteria

- [x] A template sets each option; the sandbox's sentry starts with it, and a start without the sentry that names one is refused.
- [x] With a feature off, its calls answer as listed and the filter refuses its numbers.
- [ ] The language suites pass with the defaults.
- [ ] The cost of a copy in place of the pages is a row of the measurements.

## References

- `docs/sentry/integration.md`, the table of options
- `docs/sentry/network-and-ipc.md`, "Paths of the guest's sockets that stay open"
