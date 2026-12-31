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

## Alternatives considered

Off by default: it would break templates that work today, and nothing tells their owners why.

## Acceptance criteria

- [ ] A template sets each option; the sandbox's sentry starts with it, and a start without the sentry that names one is refused.
- [ ] With a feature off, its calls answer as listed and the filter refuses its numbers.
- [ ] The language suites pass with the defaults.
- [ ] The cost of a copy in place of the pages is a row of the measurements.

## References

- `docs/sentry/integration.md`, the table of options
- `docs/sentry/network-and-ipc.md`, "Paths of the guest's sockets that stay open"
