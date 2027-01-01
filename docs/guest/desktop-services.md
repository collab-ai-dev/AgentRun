# Desktop services

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How clients drive a desktop guest: the shared protocol, screen and pointer, Windows desktops (grants, accounts, RDP, states), macOS accessibility (requests, bounds, grants), and the limits |
| Owner area | guest |
| Depends on | [node/network/ingress.md](../node/network/ingress.md#desktop-routes), [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md), [guest/windows.md](windows.md), [guest/macos.md](macos.md) |

## Protocol

Desktop requests and answers are typed values of one protocol crate, whose contract is [contracts/schemas/desktop.schema.json](../contracts/schemas/desktop.schema.json), shared by the SDK and the guest helpers; both check each
request against its bounds. A helper is a **one-shot process** started through the agent's exec, by the node (macOS) or by the SDK (Windows): it reads one bounded request from standard input with a deadline, writes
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

Where no element tree helps (a canvas, a remote desktop), a client reads the screen and points at coordinates. **The node serves both**
([node/network/ingress.md](../node/network/ingress.md#desktop-routes)): the SDK's `screen` answers a PNG of the display, `pointer` sends moves,
taps, drags and wheel turns at display pixels (`PointerRequest` of [contracts/schemas/desktop.schema.json](../contracts/schemas/desktop.schema.json), 1 to 32 actions), answered `204`.

| | macOS | Android |
|---|---|---|
| The display | 1920x1080, one pixel a point: the VM's framebuffer | 720x1280, or turned with its application: Android's `screencap` |
| A tap | Left, right or middle, held for `hold_ms` (0 to 10,000) | One finger; a tap with `hold_ms` is a long press |
| A drag | `duration_ms` 50 to 10,000, 200 without it | The same |
| The wheel | `notches` up or down and `notches_right` across, 50 pixels each, posted by the helper: it needs the agent and its PostEvent grant | The same, as a mouse at that point; a notch is 96 pixels |
| A move alone | Yes | Refused: a touch screen has no pointer |
| Without the guest's agent | The screen, and every action but the wheel | Nothing |

Keys come from the helper, not from the pointer devices.

On Android the answer says that a touch was sent, not that anything took it: look at the screen after it. A long press needs a `hold_ms` of 500 or more. A
drag of the default length flings, so the content moves on after the finger left: for an exact distance ask for a `duration_ms` of about 1,000. Two taps of one request are a double tap.

A client that polls the screen sends back the picture's `ETag` and is answered `304` while nothing changed: the SDK's `screen_if_changed`. A screen may be read again after any refusal. A pointer request is sent again
only after a refusal that is `retryable`, for nothing was done then: any other end, a lost connection included, may have done a part of it, and a click done twice is another click. `agentrun desktop screen <id> --output <file>`
writes the PNG to a new file, and `desktop pointer <id> --actions <file>` sends the actions of a JSON file.

## Windows

A Windows desktop opens **on demand**: the image disables RDP during ordinary boot, and the SDK runs the one-shot helper `agentrun-desktop-windows` to open, inspect or close a desktop.

| Part | Behavior |
|---|---|
| Grant | The client saves its `DesktopGrant` before it asks for setup; one grant owns one local desktop account; a retry reuses the saved grant. One grant holds a desktop at a time: another is refused until the holder's is closed, because a new password ends no session that is connected. A grant names its sandbox, and is refused in any other |
| Ownership | The guest publishes an ownership record (a password digest, never the password) before it changes the account or listener, and has it on disk first (not for a fork: a clone that dies starts again from its checkpoint); an exclusive file handle serializes helpers, and one that waits over 5 seconds is refused; the record lives in `C:\Program Files\AgentRun\desktop` |
| Account | Member of Users and Remote Desktop Users, never an administrator. Its comment carries the grant that owns it: an account of that name that the image or a tenant's program made is refused, and nothing of it changes. It stays disabled until the listener is about to start |
| Transport | RDP with TLS and network-level authentication; the image blocks inbound RDP, and the ticketed port tunnel reaches guest loopback; Windows makes the listener's certificate itself when the terminal service starts and finds none, so an open deletes those that are there, each with its key; the descriptor carries the new one's SHA-256, which clients verify before sending credentials. An open answers only once the service runs and the listener takes a connection (30 seconds each) |
| CLI | `agentrun desktop open <id> --grant <file>` writes the grant to a new file that only its owner reads, and then opens; the same file reaches the same desktop again. `desktop inspect` and `desktop close` take the file, and `desktop browser` writes a browser's link to another new file. No command prints the password or the link |
| Native client | The CLI's `desktop connect` writes an RDP file with no password and serves the ticketed tunnel on loopback. It prints the certificate's digest, which the person compares |
| Browser | [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md) |
| Fork | A clone keeps the account and SID (its interactive processes survive) but the captured grant is revoked: the helper denies sessions, disables the account, disconnects the copied transport, stops both services and deletes the copied certificate and key. Every step is tried, a failure is answered, and the clone takes no work before a repeat succeeded. A child grant reuses the account with a new password and certificate; a claim that fails keeps the account, disabled, with the programs that run in it |
| Close | Deny new sessions, disable the account, log the session off with a bounded wait, stop the RDP redirector before the terminal service, delete the certificate, delete the account. A step that fails stops none of the others but the account's deletion; the first failure is answered, and a repeat goes on. A service in the middle of a start is waited for, and an image without the redirector is no failure. Profile files may stay on the instance disk until the sandbox's deletion |

| State | Behavior |
|---|---|
| Preparing | Only the exact grant can retry; another grant cannot take its account |
| Ready | A retry keeps the credentials and checks that the listener answers with the retained certificate |
| Closing | New opens fail; close retries native cleanup |
| Closed | Close is idempotent; the grant cannot open again; a new grant puts the old one in a bounded revocation history, never evicted (a full history refuses new grants). A clone begins its history anew with the grant it captured |
| Setup failure | The helper denies access and cleans the owned account before it answers; where that fails too, the answer says both |
| Certificate change, or a listener that takes no connection | Inspect and open refuse the descriptor |
| A connection during the teardown of the user's previous one | Windows may show a connection-limit screen; the session and its processes remain, and a later reconnect reaches it (a stated Windows limit; no automatic retry) |

Agent exec runs in session zero; RDP input runs in the interactive session.

**Diagnostics.** The SDK's `windows_diagnostics` runs a read-only PowerShell script through authenticated exec, so it needs a live agent, and is bounded at 90 seconds. It answers
`WindowsDiagnostics` of [contracts/schemas/desktop.schema.json](../contracts/schemas/desktop.schema.json) with twelve sections in a fixed order: `os`, `services`, `sessions`, `network`, `devices`, and the last 20 events of the channels
`System`, `Application`, Winlogon, User Profile Service, the terminal service's session manager and connection manager, and RdpCoreTS. A section's output is cut at 32,768 characters, and what a probe cannot read is the error of its own section. The answer
holds the tenant's data: it is collected only on request, and `agentrun desktop diagnose <id> --output <file>` writes it to a new file that only its owner reads.

## macOS

A client drives a macOS desktop through its **accessibility tree**, one typed request at a time: the SDK's `accessibility`, or `agentrun desktop accessibility <id> --request <file>`, which prints the
answer. **The node runs `agentrun-desktop-macos` for it** ([node/network/ingress.md](../node/network/ingress.md#desktop-routes)), 60 seconds for each request, so a client needs no right to run
commands in the guest and knows no path in it. A request wakes a paused sandbox, for whoever asks for elements is about to work.

| Operation | What the helper does |
|---|---|
| `tree` | Reads an application's elements depth first, one batched attribute read per element, under a depth, an element count and a deadline of 30 seconds; says when there was more |
| `element_at` | Finds the element at a screen point and its path |
| `press` | `AXPress` |
| `set_value` | Sets `AXValue` |
| `focus` | Makes the element's application frontmost, then sets `AXFocused` |
| `keys` | Posts the text as Unicode key events, then each chord, at the HID event tap, and waits one interval after each key. A typed character goes out on its own ANSI key where it has one (Return, Tab and Space included), for programs that read key codes |
| `scroll` | Turns the wheel where the pointer is, at most 1,000 pixels each way; the pointer route's wheel uses it |

A request names an element by its path (the application's process and each child's index); the helper resolves the path again and refuses it when the element there has another role
than the path says; an element that reports no role is `AXUnknown`. A tree read leaves out a child that is one of its own ancestors, and an element that went away or does not answer, with
what is below it; its siblings keep their indexes, and only the application itself must answer. **Without an application** a tree read takes the owner of the frontmost ordinary window; a
desktop that has just started has none, which is a refusal and not a busy application: open one first, or name a process. A session that is locked shows none either, and the refusal says that it is locked;
`keys` still reach the login window, so a client that knows the password can unlock it. An element's `identifier` is the name that its application's author gave it (`AXIdentifier`), which stays when its title is translated.
An application that does not answer its accessibility messages makes the helper exit with a retry status: a read may be sent again, and an action may not, for it may have been done. **Grants**: the agent holds the session's Accessibility and PostEvent grants, naming the agent's designated
requirement (the signing certificate, with no code hash), so every agent the certificate signs holds them and an ad hoc one is refused; the helper's grant counts through its
responsible process, the agent. Without a grant the helper refuses before it reads or posts anything.

## Helper bounds

Both helpers and the SDK check every request against these bounds ([contracts/schemas/desktop.schema.json](../contracts/schemas/desktop.schema.json)
carries them as `maxLength`, `maxItems` and `maximum`):

| Bound | Value |
|---|---|
| One request on standard input | 8,192 bytes |
| One answer | 8 MiB |
| A tree read | Depth at most 64; 1 to 4,096 elements |
| A text an element reports | Cut at 512 characters |
| Typed input | At most 1,024 characters and 64 chords; 30 ms after every key (macOS) |
| Exit status | 75 (`EX_TEMPFAIL`) when an application is busy; 1 for any other refusal |
| One turn of the wheel | At most 1,000 pixels up or down, and as many across |
| Windows grant revocations remembered | 64 |
| Helper paths | macOS `/usr/local/libexec/agentrun/agentrun-desktop-macos`; Windows `C:\Program Files\AgentRun\agent\agentrun-desktop-windows.exe` |

## Limits

| Limit | Where |
|---|---|
| The screen is served as still images only, not a stream | Excluded, needs approval ([product/capabilities.md](../product/capabilities.md#excluded)) |
| An element path reflects the interface when read; an application still opening windows may change an index | Known |
| No independent Windows console for diagnostics | Excluded, needs approval |
