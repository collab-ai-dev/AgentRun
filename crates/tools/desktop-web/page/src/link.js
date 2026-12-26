// The desktop link: what stands behind the `#` of the page's address. A browser sends that part
// to no server, so neither a proxy nor the gateway sees it.

/** The longest fragment that is read. */
export const MAX_FRAGMENT_CHARS = 16384;

/** The command that makes a new link. */
export const NEW_LINK = "Make a new one with `agentrun desktop browser`.";

const ACCESS = ["sandbox_id", "data_plane_endpoint", "connect_ticket", "certificate_sha256"];
const LAUNCH = ["access", "username", "password", "ticket_expires_at"];

/** Whether `value` is an object with exactly these fields. */
function hasFields(value, names) {
  return (
    typeof value === "object" &&
    value !== null &&
    Object.keys(value).length === names.length &&
    names.every((name) => Object.hasOwn(value, name))
  );
}

/**
 * Reads a fragment, with or without its `#`: the sandbox, the access that the gateway is given,
 * the login, and when the ticket ends (Unix seconds). Null for anything else: what was wrong would
 * be a part of a secret.
 */
export function readLink(fragment) {
  const text = fragment.replace(/^#/, "");
  if (text.length > MAX_FRAGMENT_CHARS || !/^[A-Za-z0-9_-]+$/.test(text)) return null;
  let launch;
  try {
    const bytes = Uint8Array.from(
      atob(text.replaceAll("-", "+").replaceAll("_", "/")),
      (char) => char.charCodeAt(0),
    );
    launch = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    return null;
  }
  if (!hasFields(launch, LAUNCH) || !hasFields(launch.access, ACCESS)) return null;
  const texts = [launch.username, launch.password, ...ACCESS.map((name) => launch.access[name])];
  if (!texts.every((value) => typeof value === "string" && value !== "")) return null;
  if (!/^[0-9a-f]{64}$/.test(launch.access.certificate_sha256)) return null;
  if (!Number.isSafeInteger(launch.ticket_expires_at)) return null;
  return {
    sandbox: launch.access.sandbox_id,
    access: JSON.stringify(launch.access),
    username: launch.username,
    password: launch.password,
    expiresAt: launch.ticket_expires_at,
  };
}

/** Whether the link's ticket still opens a connection at `now` (Unix seconds). */
export function isUsable(link, now) {
  return now < link.expiresAt;
}
