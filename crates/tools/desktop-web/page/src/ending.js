// How a session ended, in the words the page shows, and whether another connection may bring the
// desktop back.

import { NEW_LINK } from "./link.js";

/** The close codes of the gateway, and 1006 of a lost network, after which the desktop is there. */
export const RECONNECTABLE = [1001, 1006, 1011, 4000, 4001, 4002];

/** What the RDP client calls its errors. */
const KIND = {
  wrongPassword: 1,
  logonFailure: 2,
  accessDenied: 3,
  proxyConnect: 5,
  negotiation: 6,
};

/** The TLS alert of a certificate that is not the one the link names. */
const BAD_CERTIFICATE = 42;

const again = (text) => ({ text, reconnect: true });
const final = (text) => ({ text, reconnect: false });

export const LEFT = again("Disconnected. The programs keep running.");
export const EXPIRED = final(`This link can no longer connect. ${NEW_LINK}`);
export const NO_LINK = final(`This page opens a desktop from a link. ${NEW_LINK}`);
export const NO_WASM = final(
  "This browser cannot run the desktop client. Use a current Chrome, Edge, Firefox or Safari.",
);

/** A refusal before the desktop opened, from the gateway's HTTP status. */
function refused(status) {
  switch (status) {
    case 401:
      return EXPIRED;
    case 403:
      return final(`This gateway does not open that desktop. ${NEW_LINK}`);
    case 429:
      return again("This desktop has as many viewers as it may have.");
    case 503:
      return again("The gateway is full, or the sandbox does not run now.");
    case 502:
      return again("The sandbox cannot be reached now.");
    case 504:
      return again("The sandbox did not answer in time.");
    default:
      return again(`The desktop was refused (${status}).`);
  }
}

/** Why a connection failed: the client's error, and the code its socket closed with, if any. */
export function failed(error, code) {
  const kind = typeof error?.kind === "function" ? error.kind() : undefined;
  const details =
    typeof error?.rdcleanpathDetails === "function" ? error.rdcleanpathDetails() : undefined;
  if (details?.tlsAlertCode === BAD_CERTIFICATE) {
    return final(`The desktop was closed or copied since this link was made. ${NEW_LINK}`);
  }
  if (details?.httpStatusCode !== undefined) return refused(details.httpStatusCode);
  if (details?.tlsAlertCode !== undefined) {
    return final(`The desktop's encryption failed (alert ${details.tlsAlertCode}).`);
  }
  if (kind === KIND.negotiation) return final("The desktop offers no login that this page knows.");
  if ([KIND.wrongPassword, KIND.logonFailure, KIND.accessDenied].includes(kind)) {
    return final(`Windows refused the login of this link. ${NEW_LINK}`);
  }
  // A browser does not say why a socket did not open.
  if (kind === KIND.proxyConnect) return again("The gateway took no connection: it may be full.");
  return closed(code);
}

/** Why Windows ended the session, in its own words: a sign-out, an administrator, a new session.
 *  They come before the connection ends, whatever that one's code is. */
export function said(reason) {
  return final(`Windows ended the session: ${reason}`);
}

/** What the end of a connection means, from the code its socket closed with. */
export function closed(code) {
  switch (code) {
    case 1000:
      return final("Windows ended the session.");
    case 1001:
      return again("The gateway restarts.");
    case 4003:
      return final("This desktop was opened elsewhere.");
    case 4000:
      return again("Connection lost: this computer did not answer.");
    default:
      return RECONNECTABLE.includes(code) || code === undefined
        ? again("Connection lost.")
        : final(`The connection ended (${code}).`);
  }
}
