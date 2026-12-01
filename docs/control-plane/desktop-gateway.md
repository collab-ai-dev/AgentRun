# Desktop gateway

| Field | Value |
|---|---|
| Status | Normative. Proposed target design; no implementation exists. |
| Scope | `agentrun-desktop-gateway`, which lets a browser reach a desktop guest's RDP session over the data plane: what it is, the browser client, the first frame, its checks, its bounds and what it never holds |
| Owner area | control-plane |
| Depends on | [guest/desktop-services.md](../guest/desktop-services.md), [contracts/tickets.md](../contracts/tickets.md), [node/network/ingress.md](../node/network/ingress.md) |

## What it is

The gateway adapts a browser's WebSocket to the ticketed guest **port stream** of the owner node (owner ingress, `GET /v1/sandboxes/{id}/ports/{port}`). **The host
decodes and transcodes no desktop frame**: the browser runs the protocol client. Each gateway loads immutable assets and an operator-configured list of owner
endpoints before it serves; it starts no per-sandbox process and needs no control-plane credential, database or shared session store, so replicas serve the same
guests, and a reconnect opens another transport to the retained desktop session.

## Browser client

The browser UI is a Rust WebAssembly page with a pinned RDP client (IronRDP) that decodes frames and sends input.

1. The SDK's desktop call inspects the desktop ([guest/desktop-services.md](../guest/desktop-services.md#windows)) and obtains a `connect` ticket; the CLI's `desktop browser` saves the link in a private file.

2. The URL fragment carries the launch data; the page erases it before connecting and keeps credentials only in memory: no cookie and no local storage.

3. The page's **first WebSocket frame** carries the connect ticket, the owner endpoint and the certificate pin of the guest's listener.

4. The RDP password stays in the browser's protocol client and its NLA exchange with the guest.

Assets load from the same origin; the page disables clipboard, file, camera and microphone access.

## Checks

| Check | Rule |
|---|---|
| Origin | Exactly the configured browser origin |
| Owner endpoint | One of the configured owner endpoints |
| Port | The fixed RDP port |
| Ticket | The owner verifies the connect ticket for the named sandbox before it opens the guest port |
| Guest TLS | TLS with NLA required; the listener certificate's pin and the TLS handshake signatures verified |
| Refused | Arbitrary destinations, preconnection blobs, VMConnect, server-authentication overrides |
| Listener | Binds loopback; a reverse proxy terminates HTTPS and keeps the public origin; plain HTTP only for a loopback development origin |

Connection admission, message size, handshake time and stalled writes have explicit bounds: at most 128 connections by default (a setting of 1 to 4,096); a WebSocket message and frame of at most 1 MiB with a write buffer of at most 2 MiB; an RDP handshake of at most 16 KiB; a 20 s deadline on each read and write; a heartbeat every 20 s releases a disconnected browser stream. Handshake refusals use
RDCleanPath only before negotiation completes; after it, a relay error closes the WebSocket with a fixed reason and sends no extra RDP data. Logs carry fixed error
categories and no credentials.

## What it never holds

A tenant bearer, a node credential, a ticket seed, a store client, a desktop password, or a decoded frame.
