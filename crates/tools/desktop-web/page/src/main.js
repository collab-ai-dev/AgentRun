// The page around the RDP client: it takes the link out of the address, gives the client what it
// needs, and says in words what happens. It keeps the login in this module's memory alone: no
// cookie, no storage, and a reload forgets the desktop.

import { EXPIRED, LEFT, NO_LINK, NO_WASM, failed, said } from "./ending.js";
import { NEW_LINK, isUsable, readLink } from "./link.js";

const DESTINATION = "agentrun-desktop:3389";
const DESKTOP = { width: 1280, height: 800 };
/** After this long without a key or the pointer the page asks: an open desktop keeps its sandbox
 *  awake. */
const FORGOTTEN_MS = 4 * 60 * 60 * 1000;
const ANSWER_MS = 5 * 60 * 1000;
const LOOK_MS = 15 * 1000;

const $ = (id) => document.getElementById(id);
const now = () => Date.now() / 1000;

/** The desktop this page opens, and whether a session of it is open or opening. */
let link = null;
let isOpen = false;
/** Set when the person ends the session, so that its end is no failure. */
let isLeaving = false;
let client = null;
let lastInput = 0;
let lastCode;

/** The RDP client opens its socket itself and tells nobody how it closed. */
class WatchedSocket extends WebSocket {
  constructor(...args) {
    super(...args);
    lastCode = undefined;
    this.addEventListener("close", ({ code }) => {
      lastCode = code;
    });
  }
}
globalThis.WebSocket = WatchedSocket;

/** Takes the link out of the address before anything else happens: nothing keeps it after. */
function takeLink() {
  const fragment = location.hash;
  history.replaceState(null, "", location.pathname);
  return fragment === "" ? null : { read: readLink(fragment) };
}

function show(state, { reconnect = false } = {}) {
  $("state").textContent = state;
  for (const id of ["menu", "keys", "leave"]) $(id).hidden = !isOpen || state !== link?.sandbox;
  $("again").hidden = isOpen || !reconnect;
  $("screen").classList.toggle("dark", $("leave").hidden);
  if (!isOpen) $("screen").hidden = true;
  showTime();
}

function showTime() {
  if (link === null) {
    $("until").textContent = "";
  } else if (isUsable(link, now())) {
    const end = new Date(link.expiresAt * 1000);
    const time = end.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    $("until").textContent = `This link can reconnect until ${time}.`;
  } else {
    $("until").textContent = `This link can no longer reconnect. ${isOpen ? NEW_LINK : ""}`;
    if (!isOpen && !$("again").hidden) end(EXPIRED);
  }
}

/** Shows how the session ended; an end for good also forgets the login. */
function end(ending) {
  isOpen = false;
  if (!ending.reconnect) link = null;
  show(ending.text, ending);
}

/** The RDP client, loaded once. */
async function load() {
  const [{ Backend, credentialsCallback, displayControl, init }] = await Promise.all([
    import("./iron-remote-desktop-rdp.js"),
    import("./iron-remote-desktop.js"),
  ]);
  await init("ERROR");
  const element = document.createElement("iron-remote-desktop");
  element.setAttribute("scale", "fit");
  element.module = Backend;
  const ready = new Promise((resolve) => {
    element.addEventListener("ready", (event) => resolve(event.detail.irgUserInteraction), {
      once: true,
    });
  });
  $("screen").replaceChildren(element);
  const ui = await ready;
  // Nothing of this computer reaches the guest but keys, the pointer and the size.
  ui.setEnableClipboard(false);
  ui.setEnableAutoClipboard(false);
  return { ui, element, credentialsCallback, displayControl };
}

async function open() {
  if (isOpen || link === null) return;
  if (!isUsable(link, now())) {
    end(EXPIRED);
    return;
  }
  isOpen = true;
  isLeaving = false;
  const opened = link;
  $("screen").hidden = false;
  show("Connecting");
  try {
    client ??= load();
    client = await client;
  } catch (error) {
    console.error("the desktop client did not load", error?.name);
    client = null;
    end(NO_WASM);
    return;
  }
  const { ui, element, credentialsCallback, displayControl } = client;
  let reason;
  try {
    const { username, password } = opened;
    const config = ui
      .configBuilder()
      .withDestination(DESTINATION)
      .withProxyAddress(`${location.origin.replace(/^http/, "ws")}/connect`)
      .withAuthToken(opened.access)
      .withDesktopSize(DESKTOP)
      .withExtension(displayControl(false))
      .withExtension(credentialsCallback(() => ({ username, password, domain: "." })))
      .build();
    const session = await ui.connect(config);
    if (isLeaving) ui.shutdown();
    lastInput = Date.now();
    ui.setVisibility(true);
    show(link.sandbox);
    element.focus();
    reason = (await session.run()).reason();
  } catch (error) {
    ui.setVisibility(false);
    console.error("the desktop ended", error?.kind?.(), lastCode);
    end(isLeaving ? LEFT : failed(error, lastCode));
    return;
  }
  ui.setVisibility(false);
  end(isLeaving ? LEFT : said(reason));
}

function leave() {
  isLeaving = true;
  client?.ui?.shutdown();
}

/** Asks in the page's own dialog; after `limit` milliseconds without an answer it is `no`. */
function ask(question, yes, no, limit) {
  $("question").textContent = question;
  $("yes").textContent = yes;
  $("no").textContent = no;
  const dialog = $("ask");
  dialog.returnValue = "no";
  dialog.showModal();
  const timer = limit && setTimeout(() => dialog.close("no"), limit);
  return new Promise((resolve) => {
    const answered = () => {
      clearTimeout(timer);
      resolve(dialog.returnValue === "yes");
    };
    dialog.addEventListener("close", answered, { once: true });
  });
}

/** A new link in the open page: of the same desktop it lives on with it; another one replaces the
 *  session only when the person says so. */
async function follow() {
  const taken = takeLink();
  if (taken === null) return;
  const next = taken.read;
  if (next === null || !isUsable(next, now())) {
    if (!isOpen) end(next === null ? NO_LINK : EXPIRED);
    return;
  }
  if (isOpen && next.sandbox === link?.sandbox) {
    link = next;
    showTime();
    return;
  }
  if (isOpen) {
    const question = `Leave ${link.sandbox} and open ${next.sandbox}? Its programs keep running.`;
    if (!(await ask(question, "Open the other", "Stay"))) return;
    if (isOpen) {
      leave();
      await ended();
    }
  }
  link = next;
  await open();
}

/** Resolves once no session is open. */
async function ended() {
  while (isOpen) await new Promise((resolve) => setTimeout(resolve, 50));
}

async function look() {
  showTime();
  if (!isOpen || $("ask").open || Date.now() - lastInput < FORGOTTEN_MS) return;
  const question = "Are you still there? An open desktop keeps its sandbox awake.";
  if (await ask(question, "Stay", "Disconnect", ANSWER_MS)) lastInput = Date.now();
  else leave();
}

for (const input of ["keydown", "pointermove", "pointerdown", "wheel"]) {
  const note = () => {
    lastInput = Date.now();
  };
  addEventListener(input, note, { capture: true, passive: true });
}
$("menu").addEventListener("click", () => client.ui.metaKey());
$("keys").addEventListener("click", () => client.ui.ctrlAltDel());
$("leave").addEventListener("click", leave);
$("again").addEventListener("click", open);
addEventListener("hashchange", follow);
setInterval(look, LOOK_MS);

if (location.hash === "") end(NO_LINK);
else await follow();
