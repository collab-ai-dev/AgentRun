# Desktop services

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How clients drive a desktop guest: the shared protocol, screen and pointer, Windows desktops (grants, accounts, RDP, states), macOS accessibility (requests, bounds, grants), and the limits |
| Owner area | guest |
| Depends on | [node/network/ingress.md](../node/network/ingress.md#desktop-routes), [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md), [guest/windows.md](windows.md), [guest/macos.md](macos.md) |

## Protocol

Desktop requests and answers are typed values of one protocol crate, whose contract is [contracts/schemas/desktop.schema.json](../contracts/schemas/desktop.schema.json), shared by the SDK and the guest helpers; both check each
request against its bounds. A helper is a **one-shot process** started through authenticated agent exec: it reads one bounded request from standard input with a deadline, writes
one answer to standard output, and keeps nothing between requests. **The resident agent links no desktop library**, and normal guest boot starts no desktop worker.

## Gateway connection

RDP listens on guest port 3389. The browser's IronRDP opens the gateway's WebSocket and sends, as its **first frame**, one binary DER
`RDCleanPathPdu` of version 1 (at most 16 KiB): its `proxy_auth` is the JSON `DesktopProxyAccess`, its `destination` is `agentrun-desktop:3389`, and
it carries the X.224 connection request (11 to 4,096 bytes); a frame carrying an error, server authentication, a preconnection blob, a certificate
chain or a server address is refused. **The gateway terminates the guest's TLS**: it relays the X.224 request, requires network-level authentication
(protocol flags 2 or 8), opens a TLS 1.2 or 1.3 client connection to the guest pinned by the descriptor's certificate SHA-256 with handshake
signatures verified, answers an `RDCleanPath` response holding the peer's chain, and then relays bytes; CredSSP with the password runs in the browser.
The native CLI path forwards raw TCP to port 3389, so the native RDP client terminates TLS and must check the printed digest.

## Screen and pointer

Where no element tree helps (a canvas, a remote desktop), a client reads the screen and points at coordinates. **The node serves both itself from the VM's display and pointer
devices, with no guest service** ([node/network/ingress.md](../node/network/ingress.md#desktop-routes)): the SDK's `screen` answers a PNG of the display, `pointer` sends moves,
taps, drags and wheel turns at display pixels (1920x1080, one pixel a point): `PointerRequest` of [contracts/schemas/desktop.schema.json](../contracts/schemas/desktop.schema.json), 1 to 32 actions, answered `204`. Keys come from the helper, not from the pointer devices.

## Windows

A Windows desktop opens **on demand**: the image disables RDP during ordinary boot, and the SDK runs the one-shot helper `agentrun-desktop-windows` to open, inspect or close a desktop.

| Part | Behavior |
|---|---|
| Grant | The client saves its `DesktopGrant` before it asks for setup; one grant owns one local desktop account; a retry reuses the saved grant |
| Ownership | The guest publishes an ownership record (a password digest, never the password) before it changes the account or listener; an exclusive file handle serializes helpers; the record lives in `C:\Program Files\AgentRun\desktop` |
| Account | Member of Users and Remote Desktop Users, never an administrator |
| Transport | RDP with TLS and network-level authentication; the image blocks inbound RDP, and the ticketed port tunnel reaches guest loopback; an open creates an instance certificate whose SHA-256 the descriptor carries, which clients verify before sending credentials |
| CLI | `agentrun desktop open <id> --grant <file>` writes the grant to a new file that only its owner reads, and then opens; the same file reaches the same desktop again. `desktop inspect` and `desktop close` take the file, and `desktop browser` writes a browser's link to another new file. No command prints the password or the link |
| Native client | The CLI's `desktop connect` writes an RDP file with no password and serves the ticketed tunnel on loopback. It prints the certificate's digest, which the person compares |
| Browser | [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md) |
| Fork | A clone keeps the account and SID (its interactive processes survive) but the captured grant is revoked: the helper disables the account, disconnects the copied transport and deletes the copied certificate and key; a child grant reuses the account with a new password and certificate |
| Close | Deny new sessions, disable the account, log the session off with a bounded wait, stop the RDP redirector before the terminal service, delete the account; profile files may stay on the instance disk until the sandbox's deletion |

| State | Behavior |
|---|---|
| Preparing | Only the exact grant can retry; another grant cannot take its account |
| Ready | A retry keeps the credentials and checks the retained certificate |
| Closing | New opens fail; close retries native cleanup |
| Closed | Close is idempotent; the grant cannot open again; a new grant puts the old one in a bounded revocation history, never evicted (a full history fails rotation explicitly) |
| Setup failure | The helper denies access and cleans the owned account before it answers |
| Certificate change | Inspect and open refuse the descriptor |
| A connection during the teardown of the user's previous one | Windows may show a connection-limit screen; the session and its processes remain, and a later reconnect reaches it (a stated Windows limit; no automatic retry) |

Agent exec runs in session zero; RDP input runs in the interactive session. Diagnostics (`windows_diagnostics`) collect bounded terminal-service, login, profile, application and system
events through authenticated exec, so they need a live agent.

## macOS

A client drives a macOS desktop through its **accessibility tree**, one typed request at a time, through `agentrun-desktop-macos`:

| Operation | What the helper does |
|---|---|
| `tree` | Reads an application's elements depth first, one batched attribute read per element, under a depth and an element count; says when there was more |
| `element_at` | Finds the element at a screen point and its path |
| `press` | `AXPress` |
| `set_value` | Sets `AXValue` |
| `focus` | Makes the element's application frontmost, then sets `AXFocused` |
| `keys` | Posts the text as Unicode key events, then each chord, at the HID event tap, one key per interval |

A request names an element by its path (the application's process and each child's index); the helper resolves the path again and refuses it when the element there has another role
than the path says. A tree read leaves out a child that is one of its own ancestors. An application that does not answer its accessibility messages makes the helper exit with a retry
status, which the SDK returns as the retryable `accessibility_busy`. **Grants**: the agent holds the session's Accessibility and PostEvent grants, naming the agent's designated
requirement (the signing certificate, with no code hash), so every agent the certificate signs holds them and an ad hoc one is refused; the helper's grant counts through its
responsible process, the agent. Without a grant the helper refuses before it reads or posts anything.

## Helper bounds

Both helpers and the SDK check every request against these bounds ([contracts/schemas/desktop.schema.json](../contracts/schemas/desktop.schema.json)
carries them as `maxLength`, `maxItems` and `maximum`):

| Bound | Value |
|---|---|
| One request on standard input | 8,192 bytes |
| One answer | 8 MiB |
| A tree read | Depth at most 64; at most 4,096 elements |
| A text an element reports | Cut at 512 characters |
| Typed input | At most 1,024 characters and 64 chords; one key every 30 ms (macOS) |
| Exit status | 75 (`EX_TEMPFAIL`) when an application is busy, which the SDK returns as `accessibility_busy`; 1 for any other refusal |
| Windows grant revocations remembered | 64 |
| Helper paths | macOS `/usr/local/libexec/agentrun/agentrun-desktop-macos`; Windows `C:\Program Files\AgentRun\agent\agentrun-desktop-windows.exe` |

## Limits

| Limit | Where |
|---|---|
| The screen is served as still images only, not a stream | Excluded, needs approval ([product/capabilities.md](../product/capabilities.md#excluded)) |
| An element path reflects the interface when read; an application still opening windows may change an index | Known |
| No independent Windows console for diagnostics | Excluded, needs approval |
