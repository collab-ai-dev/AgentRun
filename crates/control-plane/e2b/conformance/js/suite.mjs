// The E2B SDK conformance suite through the official JavaScript SDK: the cases of the Python suite beside this
// directory, by the same names, against the same targets, which the same environment addresses (`../target.py`
// names every variable). The JavaScript SDK makes the same REST calls with an HTTP client, header names, timeouts
// and error classes of its own.
//
//     node suite.mjs [--only TEXT]
//
// AGENTRUN_E2B_SDK_JS names the directory whose node_modules holds the SDK. Refused, with status 2, where that is
// not the qualified release (unless AGENTRUN_E2B_SDK_CANDIDATE=1), where E2B_SANDBOX_URL or a required variable is
// wrong, and where a case of the Python suite is neither here nor in CELLS_OWN: the two never drift apart.
//
// One line a case, then `e2b js conformance: P of T cases passed`; the exit status is non-zero unless every case
// that ran passed and at least one ran. A case is skipped only for a capability that the target does not claim. The
// last line of a run with --only is `partial run`.

import { randomBytes } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { isDeepStrictEqual } from 'node:util'

const HERE = dirname(fileURLToPath(import.meta.url))
const QUALIFIED = JSON.parse(readFileSync(join(HERE, 'package.json'), 'utf8')).dependencies.e2b

const env = (name) => process.env[name] || undefined

function refuse(message) {
  console.log(`refused: ${message}`)
  process.exit(2)
}

if (env('E2B_SANDBOX_URL')) {
  refuse('E2B_SANDBOX_URL is set: the SDK would send every daemon call there, past the ingress')
}
if (!env('AGENTRUN_E2B_SDK_JS')) refuse('AGENTRUN_E2B_SDK_JS names no directory with the SDK installed')
const PACKAGE = resolve(env('AGENTRUN_E2B_SDK_JS'), 'node_modules', 'e2b')
const manifest = JSON.parse(readFileSync(join(PACKAGE, 'package.json'), 'utf8'))
const INSTALLED = manifest.version
if (INSTALLED !== QUALIFIED && env('AGENTRUN_E2B_SDK_CANDIDATE') !== '1') {
  refuse(`e2b@${INSTALLED} is not the qualified release ${QUALIFIED} (set AGENTRUN_E2B_SDK_CANDIDATE=1 to qualify it)`)
}
// Its ES module: the other one loads a dependency in a way that Node before 22.12 refuses.
const sdk = await import(pathToFileURL(join(PACKAGE, manifest.module)).href)
const { ALL_TRAFFIC, Sandbox, Volume } = sdk

// ---------------------------------------------------------------- the target

const API_URL = (env('E2B_API_URL') ?? '').replace(/\/+$/, '')
const KEY = env('E2B_API_KEY')
const DOMAIN = env('E2B_DOMAIN')
const TEMPLATE = env('E2B_COMPAT_TEMPLATE')
const PLAIN_TEMPLATE = env('E2B_COMPAT_PLAIN_TEMPLATE')
const SNAPSHOT_TEMPLATE = env('E2B_COMPAT_SNAPSHOT_TEMPLATE')
const USER = env('E2B_COMPAT_USER')
const RUN = { 'e2b-conformance': env('E2B_COMPAT_RUN') ?? 'unnamed' }
const SIMULATED = ['clock', 'native', 'tenants', 'rate', 'refusals']
const LIVE = ['ipv4', 'ipv6', 'volume', 'volume-write', 'native-api', 'archive', 'file-metadata']
const CAPABILITIES = ['guest', ...SIMULATED, 'snapshot', ...LIVE]
const HAS = new Set((env('E2B_COMPAT_CAPABILITIES') ?? 'guest').split(','))

const required = ['E2B_API_URL', 'E2B_API_KEY', 'E2B_DOMAIN', 'E2B_COMPAT_TEMPLATE', 'E2B_COMPAT_PLAIN_TEMPLATE']
if (['clock', 'native', 'rate', 'refusals'].some((name) => HAS.has(name))) required.push('AGENTRUN_E2B_SIM_URL')
if (HAS.has('tenants')) required.push('AGENTRUN_E2B_OTHER_KEY', 'AGENTRUN_E2B_REVOKED_KEY')
if (HAS.has('snapshot')) required.push('E2B_COMPAT_SNAPSHOT_TEMPLATE')
if (HAS.has('native-api')) required.push('AGENTRUN_API_URL', 'AGENTRUN_TENANT_TOKEN_FILE')
const missing = required.filter((name) => !env(name))
if (missing.length) refuse(`the target is not named: ${missing.join(', ')} unset`)
for (const name of HAS) if (!CAPABILITIES.includes(name)) refuse(`no such capability: ${name}`)
if (SNAPSHOT_TEMPLATE && !HAS.has('snapshot')) refuse('E2B_COMPAT_SNAPSHOT_TEMPLATE is set and the target does not claim `snapshot`')

// ---------------------------------------------------------------- checks

class Failed extends Error {}

const show = (value) => JSON.stringify(value)

function check(condition, message) {
  if (!condition) throw new Failed(message)
}

function equal(actual, expected, what) {
  if (!isDeepStrictEqual(actual, expected)) throw new Failed(`${what}: ${show(actual)}, expected ${show(expected)}`)
}

function near(actual, expected, what, slack = 15) {
  if (Math.abs(actual - expected) > slack) {
    throw new Failed(`${what}: ${actual.toFixed(0)}, expected ${expected} within ${slack}`)
  }
}

// Awaits `call`, which must reject with an error of the SDK's class `name` whose text starts with `prefix`.
async function raises(name, call, prefix = '', exactly = false) {
  let error
  try {
    await call()
  } catch (thrown) {
    error = thrown
  }
  if (!error) throw new Failed(`no ${name} was raised`)
  const is = exactly ? error.constructor === sdk[name] : error instanceof sdk[name]
  if (!is) throw new Failed(`raised ${error.constructor?.name}(${error.message}), expected ${name}`)
  if (!error.message.startsWith(prefix)) throw new Failed(`${name}(${error.message}) does not start with ${prefix}`)
  return error
}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms))

async function eventually(probe, secs, every = 1) {
  const deadline = performance.now() + secs * 1000
  for (;;) {
    const answer = await probe()
    if (answer || performance.now() >= deadline) return answer
    await sleep(every * 1000)
  }
}

// A cell's lists and states settle, they are not instant.
async function settles(probe, expected, what, secs = 15) {
  const settled = await eventually(async () => isDeepStrictEqual(await probe(), expected), secs)
  if (!settled) equal(await probe(), expected, what)
}

// ---------------------------------------------------------------- calls beside the SDK

async function http(method, url, headers = {}, body = undefined) {
  const answer = await fetch(url, {
    method,
    headers: body === undefined ? headers : { 'content-type': 'application/json', ...headers },
    body: body === undefined || typeof body === 'string' ? body : JSON.stringify(body),
  })
  return [answer.status, await answer.text()]
}

const facade = async (method, path, key, body) =>
  (await http(method, API_URL + path, key ? { 'X-API-Key': key } : {}, body))[0]

async function sim(method, path, body) {
  const [status, text] = await http(method, env('AGENTRUN_E2B_SIM_URL').replace(/\/+$/, '') + path, {}, body)
  check(status < 500, `${method} ${path} answered ${status}`)
  return text && status < 300 ? JSON.parse(text) : null
}

const now = async () => (HAS.has('clock') ? (await sim('GET', '/_sim/now')).now_ms : Date.now())
const passTime = async (secs) => HAS.has('clock') && (await sim('POST', '/_sim/advance', { ms: secs * 1000 }))
const left = async (at) => (at.getTime() - (await now())) / 1000

// ---------------------------------------------------------------- sandboxes of the run

const made = []
const labels = (extra = {}) => ({ ...extra, ...RUN })
const hex = (bytes) => randomBytes(bytes).toString('hex')
const secs = (count) => count * 1000

// `Sandbox.create` of the run: the sandbox carries the run's label and is killed after its case.
async function create({ template = TEMPLATE, metadata = {}, ...options } = {}) {
  const sbx = await Sandbox.create(template, { metadata: labels(metadata), ...options })
  made.push(sbx.sandboxId)
  return sbx
}

const stateOf = async (sbx) => (await sbx.getInfo()).state

async function reap() {
  const failed = []
  while (made.length) {
    const id = made.pop()
    try {
      await Sandbox.kill(id)
    } catch (error) {
      failed.push(`${id} (${error.message})`)
    }
  }
  return failed
}

async function listed(query, limit) {
  const paginator = Sandbox.list({ query, limit })
  const pages = []
  while (paginator.hasNext) pages.push(await paginator.nextItems())
  return pages
}

const ids = async (metadata) => (await listed({ metadata })).flat().map((s) => s.sandboxId).sort()

async function gone(id) {
  try {
    await Sandbox.getInfo(id)
    return false
  } catch (error) {
    if (error instanceof sdk.SandboxNotFoundError) return true
    throw error
  }
}

// A call of the native API as the tenant.
async function native(method, path, body) {
  const token = readFileSync(env('AGENTRUN_TENANT_TOKEN_FILE'), 'utf8').trim()
  const headers = { Authorization: `Bearer ${token}`, 'Idempotency-Key': `conformance-${hex(8)}` }
  const [status, text] = await http(method, env('AGENTRUN_API_URL').replace(/\/+$/, '') + path, headers, body)
  return [status, text ? JSON.parse(text) : null]
}

const run = (sbx, cmd, options = {}) => sbx.commands.run(cmd, { user: USER, ...options })

// ---------------------------------------------------------------- the native side of the simulated cell

const creates = () => sim('GET', '/_sim/creates')

async function lastCreate() {
  const all = await creates()
  check(all.length, 'the facade made no native create')
  return all.at(-1)
}

const sourceOf = ({ source }) => ['from' in source ? 'restore' : 'boot', source.template]

async function refused(prefix, options) {
  const count = (await creates()).length
  const error = await raises('SandboxError', () => create(options), prefix, true)
  equal((await creates()).length, count, 'native creates after a refused create')
  return error.message
}

// The inline document of the last native create's network policy, whatever its nesting.
async function policy() {
  const { network } = await lastCreate()
  check(network, 'the create carries no network')
  const stack = [network.policy]
  while (stack.length) {
    const item = stack.pop()
    if (item === null || typeof item !== 'object') continue
    if (!Array.isArray(item) && 'allow' in item) return item
    stack.push(...Object.values(item))
  }
  throw new Failed(`no inline policy: ${show(network)}`)
}

const values = (rules, name) => rules.flatMap((rule) => rule[name] ?? []).sort()
const seconds = async (at) => Math.round(await left(at))

// ---------------------------------------------------------------- cases

const MOUNT = '/mnt/conformance'
const PROVIDER = (env('E2B_COMPAT_VOLUME') ?? 's3://conformance').split('://')[0]
const cases = new Map()
const define = (suite, needs, named) => {
  for (const [name, body] of Object.entries(named)) cases.set(`${suite}.${name}`, { needs, body })
}
// What one case needs beside its group.
const alsoNeeds = (name, ...more) => cases.set(name, { ...cases.get(name), needs: [...cases.get(name).needs, ...more] })

async function refusedMount(volumeMounts, what) {
  const { message } = await raises('SandboxError', () => create({ volumeMounts }), '400:')
  check(/volumeMounts|guest path/.test(message), `the refusal of ${what} names no field: ${message}`)
}

const refusedKey = async (apiKey) => {
  await raises('AuthenticationError', () => create({ apiKey }))
  await raises('AuthenticationError', () => Sandbox.list({ apiKey }).nextItems())
}

define('control_plane', [], {
  async create() {
    const sbx = await create({ timeoutMs: secs(120), metadata: { suite: 'create' }, envs: { GREETING: 'hello' } })
    check(sbx.sandboxId, 'no sandbox ID')
    equal(sbx.sandboxDomain, DOMAIN, 'the sandbox domain')
    const info = await sbx.getInfo()
    equal(info.sandboxId, sbx.sandboxId, "the detail's sandbox ID")
    equal(info.state, 'running', 'the state')
    equal(info.metadata, labels({ suite: 'create' }), 'the metadata')
    check(info.cpuCount >= 1 && info.memoryMB >= 128, `the size: ${info.cpuCount} vCPU, ${info.memoryMB} MiB`)
    check(info.templateId, 'no template ID')
    check(/^\d+\.\d+\.\d+/.test(info.envdVersion), `the daemon release: ${info.envdVersion}`)
    const { onTimeout, autoResume } = info.lifecycle
    equal([onTimeout, autoResume], ['kill', false], 'the default lifecycle')
    near(await left(info.endAt), 120, 'seconds to the deadline')
    const lived = (info.endAt - info.startedAt) / 1000
    check(lived >= 120 && lived <= 180, `the deadline is ${lived} s after the start, not 120 to 180`)
  },
  async create_with_the_default_template() {
    const sbx = await Sandbox.create({ metadata: labels() })
    made.push(sbx.sandboxId)
    equal(await stateOf(sbx), 'running', 'the state')
  },
  async create_from_the_snapshot_template() {
    const suite = `c${hex(6)}`
    const sbx = await create({ template: SNAPSHOT_TEMPLATE, metadata: { suite } })
    const info = await sbx.getInfo()
    equal(info.state, 'running', 'the state')
    check(info.envdVersion, 'the detail names no daemon release')
    await settles(() => ids({ suite }), [sbx.sandboxId], 'the sandboxes listed')
    const same = await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(120) })
    equal(same.sandboxId, sbx.sandboxId, 'the connected sandbox')
    if (HAS.has('guest')) equal((await run(sbx, 'echo ready')).stdout, 'ready\n', "a command's output")
  },
  async connect_extends_the_deadline() {
    const sbx = await create({ timeoutMs: secs(60) })
    const same = await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(600) })
    equal(same.sandboxId, sbx.sandboxId, 'the connected sandbox')
    near(await left((await sbx.getInfo()).endAt), 600, 'seconds to the deadline after a longer connect')
    await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(10) })
    near(await left((await sbx.getInfo()).endAt), 600, 'seconds to the deadline after a shorter connect')
  },
  async set_timeout() {
    const sbx = await create({ timeoutMs: secs(300) })
    await sbx.setTimeout(secs(60))
    near(await left((await sbx.getInfo()).endAt), 60, 'seconds to the deadline after a shorter timeout')
    await Sandbox.setTimeout(sbx.sandboxId, secs(900))
    near(await left((await sbx.getInfo()).endAt), 900, 'seconds to the deadline after a longer timeout')
  },
  async kill_at_the_deadline() {
    const sbx = await create({ timeoutMs: secs(5) })
    await passTime(6)
    check(await eventually(() => gone(sbx.sandboxId), 90, 2), 'still found 90 s after a 5 s deadline')
  },
  async pause_at_the_deadline() {
    const sbx = await create({ timeoutMs: secs(10), lifecycle: { onTimeout: 'pause', autoResume: true } })
    await passTime(11)
    const paused = await eventually(async () => (await stateOf(sbx)) === 'paused', 90, 2)
    check(paused, 'not paused 90 s after a 10 s deadline')
    const { onTimeout, autoResume } = (await sbx.getInfo()).lifecycle
    equal([onTimeout, autoResume], ['pause', true], 'the lifecycle the detail answers')
    await raises('SandboxNotFoundError', () => Sandbox.setTimeout(sbx.sandboxId, secs(60)))
    await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(60) })
    equal(await stateOf(sbx), 'running', 'the state after a connect')
  },
  async egress_deny_all_with_hosts_and_domains_is_served() {
    const network = { denyOut: [ALL_TRAFFIC], allowOut: ['1.1.1.1', '10.0.0.0/8', 'example.com'] }
    equal(await stateOf(await create({ network })), 'running', 'the state')
  },
  async egress_denied_ranges_with_allowed_holes_are_served() {
    const network = { denyOut: ['10.0.0.0/8'], allowOut: ['10.1.0.0/16'] }
    equal(await stateOf(await create({ network })), 'running', 'the state')
  },
  async egress_an_allow_list_alone_is_served() {
    equal(await stateOf(await create({ network: { allowOut: ['1.1.1.1'] } })), 'running', 'the state')
  },
  async list_by_metadata() {
    const suite = `c${hex(6)}`
    const odd = { suite, label: 'a b&c=d/é' }
    const one = await create({ metadata: odd })
    const two = await create({ metadata: { suite, label: 'other' } })
    await settles(() => ids(odd), [one.sandboxId], 'the sandboxes listed by both labels')
    await settles(() => ids({ suite }), [one.sandboxId, two.sandboxId].sort(), 'the sandboxes listed by one label')
    const [[other]] = await listed({ metadata: { suite, label: 'other' } })
    equal(other.metadata, labels({ suite, label: 'other' }), "a listed sandbox's metadata")
  },
  async list_by_state() {
    const suite = `c${hex(6)}`
    const running = await create({ metadata: { suite } })
    const paused = await create({ metadata: { suite } })
    await paused.pause()
    const by = async (state) =>
      (await listed({ metadata: { suite }, state })).flat().map((s) => [s.sandboxId, s.state]).sort()
    await settles(() => by(['paused']), [[paused.sandboxId, 'paused']], 'the paused sandboxes')
    await settles(() => by(['running']), [[running.sandboxId, 'running']], 'the running sandboxes')
    equal((await by(['running', 'paused'])).length, 2, 'the sandboxes of both states')
  },
  async list_by_page() {
    const suite = `c${hex(6)}`
    const all = []
    for (let i = 0; i < 3; i++) all.push((await create({ metadata: { suite } })).sandboxId)
    all.sort()
    await settles(() => ids({ suite }), all, 'the sandboxes listed')
    const pages = await listed({ metadata: { suite } }, 2)
    equal(pages.map((page) => page.length), [2, 1], 'the page sizes')
    equal(pages.flat().map((s) => s.sandboxId).sort(), all, "the pages' sandboxes")
  },
  async pause_and_connect_resumes() {
    const sbx = await create()
    equal(await sbx.pause(), true, 'the pause')
    equal(await stateOf(sbx), 'paused', 'the state after a pause')
    const resumed = await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(120) })
    equal(await stateOf(resumed), 'running', 'the state after a connect of a paused sandbox')
  },
  async an_archived_sandbox_is_paused() {
    const suite = `c${hex(6)}`
    const sbx = await create({ metadata: { suite } })
    if (HAS.has('guest')) await sbx.files.write('/tmp/archived', suite)
    const [status, answer] = await native('POST', `/v1/sandboxes/${sbx.sandboxId}:pause`, { retention: 'archived' })
    check(status === 200 || status === 202, `the archived pause answered ${status}: ${show(answer)}`)
    const paused = async () => (await listed({ metadata: { suite }, state: ['paused'] })).flat().map((s) => s.sandboxId)
    await settles(paused, [sbx.sandboxId], 'the paused sandboxes listed, the archived one once', 90)
    equal(await stateOf(sbx), 'paused', 'the state')
    const same = await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(120) })
    equal(await stateOf(same), 'running', 'the state after a connect')
    if (HAS.has('guest')) equal(await same.files.read('/tmp/archived'), suite, 'the file after the archive')
  },
  async a_second_pause() {
    const sbx = await create()
    await sbx.pause()
    // `true` where its node holds it paused, `false` where it is archived: no error in either.
    await Sandbox.pause(sbx.sandboxId)
    equal(await stateOf(sbx), 'paused', 'the state after two pauses')
  },
  async a_paused_sandbox_takes_no_timeout() {
    const sbx = await create()
    await sbx.pause()
    await raises('SandboxNotFoundError', () => sbx.setTimeout(secs(60)))
  },
  async metrics() {
    const sbx = await create()
    const sample = async () => {
      try {
        const samples = await sbx.getMetrics()
        return samples.length ? samples : null
      } catch (error) {
        // The daemon's first figures follow its start: a 503 until then.
        if (error instanceof sdk.SandboxError && error.message.startsWith('503:')) return null
        throw error
      }
    }
    const samples = await eventually(sample, 30, 2)
    check(samples, 'no figures within 30 s of the create')
    equal(samples.length, 1, 'samples')
    const [one] = samples
    check(one.cpuCount >= 1 && one.memTotal > 0, `the figures: ${show(one)}`)
    check(one.memUsed >= 0 && one.memUsed <= one.memTotal, `memory used ${one.memUsed} of ${one.memTotal}`)
    near(await left(one.timestamp), 0, "the sample's age")
    await sbx.pause()
    await raises('SandboxError', () => sbx.getMetrics())
  },
  async kill_twice() {
    const sbx = await create()
    equal(await Sandbox.kill(sbx.sandboxId), true, 'the first kill')
    equal(await Sandbox.kill(sbx.sandboxId), false, 'the second kill')
    await raises('SandboxNotFoundError', () => Sandbox.getInfo(sbx.sandboxId))
    await raises('SandboxNotFoundError', () => Sandbox.connect(sbx.sandboxId))
  },
  async an_unknown_sandbox() {
    const unknown = `i${hex(12)}`
    await raises('SandboxNotFoundError', () => Sandbox.getInfo(unknown))
    equal(await Sandbox.kill(unknown), false, 'a kill of an unknown sandbox')
    await raises('SandboxNotFoundError', () => Sandbox.connect(unknown))
    await raises('SandboxNotFoundError', () => Sandbox.setTimeout(unknown, secs(60)))
    await raises('SandboxNotFoundError', () => Sandbox.pause(unknown))
  },
  async refusal_without_a_key() {
    equal(await facade('GET', '/v2/sandboxes'), 401, 'a list without a key')
    equal(await facade('GET', '/templates'), 401, 'an unserved route without a key')
  },
  refusal_a_malformed_key: () => refusedKey(`e2b_${'0'.repeat(40)}`),
  refusal_an_unknown_key: () => refusedKey(`e2b_${hex(32)}`),
  refusal_an_unknown_template: () =>
    raises('SandboxError', () => create({ template: `absent-${hex(4)}` }), '404:'),
  async refusal_a_template_without_the_daemon() {
    const { message } = await raises('SandboxError', () => create({ template: PLAIN_TEMPLATE }), '400:')
    check(message.includes('envd'), `the refusal does not name envd: ${message}`)
  },
  async refusal_an_unserved_field() {
    const network = { maskRequestHost: 'x.example' }
    const { message } = await raises('SandboxError', () => create({ network }), '400:')
    check(message.includes('mask'), `the refusal does not name the field: ${message}`)
    // What an SDK sends for `network.rules` and `mcp`: the first would open less than was asked, the second nothing.
    const rules = { 'api.example.com': [{ transform: { headers: { 'X-A': 'b' } } }] }
    for (const [name, body] of Object.entries({ rules: { network: { rules } }, mcp: { mcp: { browserbase: { apiKey: 'x' } } } })) {
      const headers = { 'X-API-Key': KEY }
      const [status, text] = await http('POST', `${API_URL}/sandboxes`, headers, { templateID: TEMPLATE, ...body })
      check(status === 400 && text.includes(name), `a create with ${name} answered ${status}: ${text.slice(0, 200)}`)
    }
  },
  async refusal_a_domain_without_a_deny_all() {
    const { message } = await raises('SandboxError', () => create({ network: { allowOut: ['example.com'] } }), '400:')
    check(message.includes('ALL_TRAFFIC'), `the refusal does not name ALL_TRAFFIC: ${message}`)
  },
  async refusal_an_entry_that_is_no_address_cidr_or_domain() {
    const network = { denyOut: ['not an address'] }
    const { message } = await raises('SandboxError', () => create({ network }), '400:')
    check(message.includes('not an address'), `the refusal does not name the entry: ${message}`)
  },
  refusal_a_timeout_out_of_range: () =>
    raises('SandboxError', () => create({ timeoutMs: secs(604_801) }), '400:'),
  refusal_a_reserved_environment_name: () =>
    raises('SandboxError', () => create({ envs: { AGENTRUN_INTERNAL_PROBE: '1' } }), '400:'),
  async refusal_a_body_above_the_limit() {
    const body = `{"templateID": "${'x'.repeat(70_000)}"}`
    equal(await facade('POST', '/sandboxes', KEY, body), 413, 'a create of 70 kB')
  },
  async refusal_unserved_routes() {
    const sbx = await create()
    await raises('SandboxError', () => sbx.createSnapshot(), '501:')
    await raises('SandboxError', () => sbx.updateNetwork({ denyOut: ['10.0.0.0/8'] }), '501:')
    for (const [method, path] of [
      ['GET', '/templates'],
      ['GET', '/snapshots'],
      ['POST', `/sandboxes/${sbx.sandboxId}/resume`],
      ['GET', `/sandboxes/${sbx.sandboxId}/logs`],
    ]) {
      equal(await facade(method, path, KEY), 501, `${method} ${path}`)
    }
  },
})

define('translation', ['native', 'clock'], {
  async a_create() {
    const sbx = await create({ timeoutMs: secs(120), metadata: { suite: 'create' }, envs: { GREETING: 'hello' } })
    const info = await sbx.getInfo()
    equal([info.cpuCount, info.memoryMB], [2, 2048], 'the size')
    equal(info.templateId, 'tenant01/base:2', 'the template and its version')
    equal(await seconds(info.endAt), 120, 'seconds to the deadline')
    const native = await lastCreate()
    equal(sourceOf(native), ['boot', 'tenant01/base@2'], 'the native source')
    equal(native.labels, labels({ suite: 'create' }), 'the native labels')
    equal(native.lifecycle.ttl_secs, 120, 'the native TTL')
    equal(native.lifecycle.on_expiry, 'kill', 'the native expiry action')
    check(show(native.env ?? null).includes('GREETING'), `the environment did not reach the create: ${show(native.env)}`)
  },
  async a_deadline_passes_at_its_second() {
    const sbx = await create({ timeoutMs: secs(60), lifecycle: { onTimeout: 'pause', autoResume: true } })
    const { lifecycle } = await lastCreate()
    equal([lifecycle.on_expiry, lifecycle.auto_resume], ['pause', true], 'the native expiry')
    await passTime(59)
    equal(await stateOf(sbx), 'running', 'the state before the deadline')
    await passTime(2)
    equal(await stateOf(sbx), 'paused', 'the state after the deadline')
  },
  async metrics_carry_the_nodes_figures() {
    const sbx = await create()
    const [one] = await sbx.getMetrics()
    equal(
      [one.cpuCount, one.memTotal, one.memUsed, one.memCache, one.diskUsed, one.diskTotal, one.cpuUsedPct],
      [2, 2_147_483_648, 536_870_912, 1_048_576, 0, 4_294_967_296, 12.5],
      "the sample's figures",
    )
    equal(one.timestamp.getMilliseconds(), 0, "the sample's time is in whole seconds")
    equal(await seconds(one.timestamp), 0, "the sample's time is the call's")
    await sbx.pause()
    await raises('SandboxError', () => sbx.getMetrics(), '409:', true)
  },
})

define('translation', ['native'], {
  async a_create_with_no_template_boots_the_default() {
    made.push((await Sandbox.create()).sandboxId)
    equal(sourceOf(await lastCreate()), ['boot', 'tenant01/base@2'], 'the native source')
  },
  async a_create_restores_a_ready_startup_snapshot() {
    await create({ template: SNAPSHOT_TEMPLATE })
    equal(sourceOf(await lastCreate()), ['restore', 'tenant01/snap@2'], 'the native source')
  },
  async a_pause_keeps_the_memory() {
    const sbx = await create()
    await sbx.pause()
    equal((await sim('GET', `/_sim/sandboxes/${sbx.sandboxId}`)).pause_kind, 'memory', 'the native pause kind')
  },
  async egress_no_internet_access() {
    await create({ allowInternetAccess: false })
    equal((await policy()).allow.mode, 'none', 'the allow mode')
  },
  async egress_deny_all_allows_only_allow_out() {
    const allowOut = ['1.1.1.1', '10.0.0.0/16', '10.1.0.0/16', 'example.com']
    await create({ network: { denyOut: [ALL_TRAFFIC], allowOut } })
    const { allow } = await policy()
    equal(allow.mode, 'rules', 'the allow mode')
    equal(values(allow.rules, 'cidrs'), ['1.1.1.1/32', '10.0.0.0/15'], 'the allowed CIDRs, aggregated')
    equal(values(allow.rules, 'domains'), ['example.com'], 'the allowed domains')
  },
  async egress_partial_deny() {
    await create({ network: { denyOut: ['10.0.0.0/8'], allowOut: ['10.0.0.0/9'] } })
    const document = await policy()
    equal(document.allow.mode, 'unrestricted', 'the allow mode')
    equal(values(document.deny, 'cidrs'), ['10.128.0.0/9'], 'the denied CIDRs less the allowed ones')
  },
  async a_refused_create_makes_no_native_one() {
    const domain = await refused('400:', { network: { allowOut: ['example.com'] } })
    check(domain.includes('deny out'), "the refusal is not the SDK's for a block-all")
    await refused('400:', { network: { denyOut: [ALL_TRAFFIC, 'example.com'] } })
    await refused('404:', { template: `absent-${hex(4)}` })
    await refused('400:', { template: PLAIN_TEMPLATE })
    await refused('400:', { network: { maskRequestHost: 'x.example' } })
  },
})

define('translation', ['clock'], {
  async a_timeout_is_exact() {
    const sbx = await create({ timeoutMs: secs(300) })
    const until = async () => seconds((await sbx.getInfo()).endAt)
    await sbx.setTimeout(secs(30))
    equal(await until(), 30, 'seconds to the deadline after a shorter timeout')
    await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(600) })
    equal(await until(), 600, 'seconds to the deadline after a longer connect')
    await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(10) })
    equal(await until(), 600, 'a shorter connect does not shorten the deadline')
  },
})

define('translation', ['tenants'], {
  a_revoked_tenant: () =>
    raises('SandboxError', () => create({ apiKey: env('AGENTRUN_E2B_REVOKED_KEY') }), '403:', true),
  async another_tenants_sandbox_is_not_found() {
    const sbx = await create()
    const apiKey = env('AGENTRUN_E2B_OTHER_KEY')
    await raises('SandboxNotFoundError', () => Sandbox.getInfo(sbx.sandboxId, { apiKey }))
    equal(await Sandbox.kill(sbx.sandboxId, { apiKey }), false, 'a kill by another tenant')
    equal(await stateOf(sbx), 'running', 'the state after it')
  },
})

define('translation', ['refusals'], {
  async a_refused_pause_raises() {
    const sbx = await create()
    const message = 'the hook before a checkpoint said no'
    await sim('POST', '/_sim/refuse-pause', { code: 'lifecycle_conflict', message })
    // One pause alone is refused: an SDK that sent it again would raise nothing.
    const busy = 'ServiceBusyError' in sdk ? 'ServiceBusyError' : 'SandboxError'
    const error = await raises(busy, () => sbx.pause(), '503:', true)
    check(error.message.includes(message), `the refusal does not say why: ${error.message}`)
    equal(await stateOf(sbx), 'running', 'the state after a refused pause')
    await sbx.pause()
    equal(await stateOf(sbx), 'paused', 'the state after the next pause')
  },
})

define('translation', ['rate'], {
  async a_spent_rate_budget() {
    await sim('POST', '/_sim/rate', { limited: true })
    try {
      await raises('RateLimitError', () => Sandbox.list().nextItems())
      await raises('RateLimitError', () => create())
    } finally {
      await sim('POST', '/_sim/rate', { limited: false })
    }
  },
})

define('volumes', [], {
  async the_volume_api_is_not_served() {
    await raises('VolumeError', () => Volume.create(`conformance-${hex(4)}`), '501:')
    equal(await facade('GET', '/volumes', KEY), 501, 'GET /volumes')
  },
  a_mount_name_without_a_provider: () => refusedMount({ [MOUNT]: 'conformance' }, 'a name without a provider'),
  a_mount_name_with_an_unknown_option: () =>
    refusedMount({ [MOUNT]: `${PROVIDER}://conformance?colour=blue` }, 'an unknown option'),
  a_mount_name_with_a_repeated_option: () =>
    refusedMount({ [MOUNT]: `${PROVIDER}://conformance?access=read_only&access=exclusive` }, 'a repeated option'),
  a_cached_shared_write_mount: () =>
    refusedMount({ [MOUNT]: `${PROVIDER}://conformance?access=shared_write&cache=true` }, 'a cached shared write'),
  a_subpath_with_a_dot_segment: () =>
    refusedMount({ [MOUNT]: `${PROVIDER}://conformance/a/../b` }, 'a `..` subpath'),
  a_mount_at_a_reserved_path: () =>
    refusedMount({ '/proc/conformance': `${PROVIDER}://conformance` }, 'a reserved guest path'),
  nested_mount_paths: () =>
    refusedMount(
      { '/mnt/outer': `${PROVIDER}://conformance`, '/mnt/outer/inner': `${PROVIDER}://conformance` },
      'nested paths',
    ),
  more_than_16_mounts: () =>
    refusedMount(
      Object.fromEntries(Array.from({ length: 17 }, (_, i) => [`/mnt/v${i}`, `${PROVIDER}://conformance`])),
      '17 mounts',
    ),
  async mounts_that_name_two_hold_budgets() {
    const volumeMounts = {
      '/mnt/one': `${PROVIDER}://conformance?access=exclusive&hold_budget_ms=30000`,
      '/mnt/two': `${PROVIDER}://conformance-two?access=exclusive&hold_budget_ms=20000`,
    }
    const { message } = await raises('SandboxError', () => create({ volumeMounts }), '400:')
    check(message.includes('one value'), `the refusal of two budgets does not say it is one value: ${message}`)
  },
})

// A sandbox with a file in it that paused at its deadline.
async function pausedAtItsDeadline(autoResume) {
  const sbx = await create({ timeoutMs: secs(10), lifecycle: { onTimeout: 'pause', autoResume } })
  const [path, text] = [`/tmp/conformance-${hex(4)}`, hex(16)]
  await sbx.files.write(path, text)
  check(await eventually(async () => (await stateOf(sbx)) === 'paused', 90), 'not paused 90 s after a 10 s deadline')
  return [sbx, path, text]
}

define('data_plane', ['guest'], {
  async commands_run() {
    const { exitCode, stdout, stderr } = await run(await create(), 'echo hello')
    equal([exitCode, stdout, stderr], [0, 'hello\n', ''], 'the result')
  },
  async commands_exit_code() {
    const sbx = await create()
    const error = await raises('CommandExitError', () => run(sbx, 'echo gone >&2; exit 3'))
    equal([error.exitCode, error.stderr], [3, 'gone\n'], 'the exit code and standard error')
  },
  async commands_stdout_and_stderr() {
    const seen = { out: '', err: '' }
    const result = await run(await create(), 'echo one; echo two >&2; echo three', {
      onStdout: (data) => void (seen.out += data),
      onStderr: (data) => void (seen.err += data),
    })
    equal([result.stdout, result.stderr], ['one\nthree\n', 'two\n'], "the result's streams")
    equal(seen, { out: 'one\nthree\n', err: 'two\n' }, 'the streams the handlers saw')
  },
  async commands_environment() {
    const sbx = await create({ envs: { FROM_CREATE: 'created' } })
    const said = async (name, envs) => (await run(sbx, `echo "$${name}"`, { envs })).stdout
    equal(await said('FROM_CREATE'), 'created\n', 'a variable of the create')
    equal(await said('FROM_RUN', { FROM_RUN: 'a b' }), 'a b\n', 'a variable of the command')
    equal(await said('FROM_CREATE', { FROM_CREATE: 'command' }), 'command\n', 'a variable of both')
    equal(await said('FROM_CREATE'), 'created\n', 'the next command')
  },
  async commands_working_directory() {
    equal((await run(await create(), 'pwd', { cwd: '/tmp' })).stdout, '/tmp\n', 'the working directory')
  },
  async commands_in_the_background() {
    const sbx = await create()
    const handle = await run(sbx, 'sleep 600', { background: true })
    const runs = async () => (await sbx.commands.list()).some((p) => p.pid === handle.pid)
    check(await eventually(runs, 10), 'the background command is not listed')
    check(await sbx.commands.kill(handle.pid), 'its kill answered false')
    check(await eventually(async () => !(await runs()), 10), 'still listed after its kill')
  },
  async files_write_and_read() {
    const sbx = await create()
    const path = `/tmp/conformance-${hex(4)}`
    equal((await sbx.files.write(`${path}.txt`, 'line one\nline two\n')).path, `${path}.txt`, 'the written path')
    equal(await sbx.files.read(`${path}.txt`), 'line one\nline two\n', 'the text read back')
    equal((await run(sbx, `cat ${path}.txt`)).stdout, 'line one\nline two\n', 'the text a command reads')
    const data = Uint8Array.from({ length: 65_536 }, (_, i) => i % 256)
    await sbx.files.write(`${path}.bin`, data.buffer)
    const back = await sbx.files.read(`${path}.bin`, { format: 'bytes' })
    check(Buffer.from(back).equals(Buffer.from(data)), `64 KiB of bytes read back as ${back.length} others`)
  },
  async files_list_rename_remove() {
    const sbx = await create()
    const base = `/tmp/conformance-${hex(4)}`
    check(await sbx.files.makeDir(base), 'makeDir answered false')
    await sbx.files.write(`${base}/a.txt`, 'a')
    await sbx.files.write(`${base}/b.txt`, 'b')
    const names = async () => (await sbx.files.list(base)).map((entry) => entry.name).sort()
    equal(await names(), ['a.txt', 'b.txt'], 'the names listed')
    await sbx.files.rename(`${base}/a.txt`, `${base}/c.txt`)
    equal(await names(), ['b.txt', 'c.txt'], 'the names after a rename')
    await sbx.files.remove(`${base}/b.txt`)
    const exists = [await sbx.files.exists(`${base}/b.txt`), await sbx.files.exists(`${base}/c.txt`)]
    equal(exists, [false, true], 'what exists')
  },
  async a_directory_watch_sees_every_file() {
    const sbx = await create()
    const base = `/tmp/conformance-${hex(4)}`
    check(await sbx.files.makeDir(base), 'makeDir answered false')
    const seen = new Set()
    const watch = await sbx.files.watchDir(base, (event) => void (event.type === 'create' && seen.add(event.name)), { timeoutMs: 0 })
    await run(sbx, `(sleep 9; for i in $(seq 100); do : > ${base}/$i; done) >/dev/null 2>&1 &`)
    check(await eventually(() => seen.size === 100, 30, 0.2), `${seen.size} of 100 files were seen`)
    await watch.stop()
    await sbx.files.write(`${base}/after`, 'x')
    await sleep(500)
    equal(seen.size, 100, 'the files seen after the stop')
  },
  async is_running_follows_the_sandbox() {
    const sbx = await create()
    equal(await sbx.isRunning(), true, 'of a running sandbox')
    await sbx.pause()
    equal(await sbx.isRunning(), false, 'of a paused sandbox')
    await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(120) })
    equal(await sbx.isRunning(), true, 'of a resumed sandbox, by the object made before the pause')
    await sbx.kill()
    check(await eventually(async () => !(await sbx.isRunning()), 15), 'a killed sandbox is said to run')
    // False would say that the file is absent.
    await raises('SandboxError', () => sbx.files.exists('/etc/passwd'))
  },
  async a_call_resumes_a_paused_sandbox() {
    const [sbx, path, text] = await pausedAtItsDeadline(true)
    equal(await sbx.files.read(path), text, 'the file, read from a paused sandbox')
    equal(await stateOf(sbx), 'running', 'the state after the read')
  },
  async a_call_resumes_nothing_without_leave() {
    const [sbx, path, text] = await pausedAtItsDeadline(false)
    await raises('SandboxError', () => sbx.files.read(path))
    equal(await sbx.isRunning(), false, 'isRunning() of the paused sandbox')
    equal(await stateOf(sbx), 'paused', 'the state after the calls')
    const same = await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(120) })
    equal(await same.files.read(path), text, 'the file after a connect')
  },
  async a_pause_keeps_files_environment_and_processes() {
    const sbx = await create({ envs: { KEPT: 'kept' } })
    const [path, text] = [`/tmp/conformance-${hex(4)}`, hex(16)]
    await sbx.files.write(path, text)
    const handle = await run(sbx, 'sleep 600', { background: true })
    // The pause ends the stream of the command, which its handle would report as an error of nobody's.
    await handle.disconnect()
    await sbx.pause()
    const same = await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(120) })
    equal(await same.files.read(path), text, 'the file after a pause and a resume')
    equal((await run(same, 'echo "$KEPT"')).stdout, 'kept\n', 'a create variable after the resume')
    const kept = (await same.commands.list()).some((p) => p.pid === handle.pid)
    check(kept, 'the background process did not survive the pause')
  },
  async a_reconnected_sdk_runs_a_command() {
    const sbx = await create()
    const again = await Sandbox.connect(sbx.sandboxId, { timeoutMs: secs(300) })
    equal((await run(again, 'true')).exitCode, 0, 'a command through a reconnected SDK')
  },
  async the_daemon_answers_its_health() {
    check(await (await create()).isRunning(), "the daemon's health answered the sandbox not running")
  },
})

// Cases of the Python suite whose subject is the cell behind the SDK, not the SDK: one SDK asks them for both.
const CELLS_OWN = new Set([
  'data_plane.a_sandbox_reads_its_id_from_its_metadata_address',
  'data_plane.a_guest_binds_port_80_beside_its_metadata_address',
  'data_plane.a_restored_daemon_accepts_a_credential_of_its_own',
  'data_plane.a_port_refuses_a_request_without_its_ticket',
  'data_plane.a_port_refuses_the_daemons_ticket',
  'data_plane.a_port_is_reached',
  'data_plane.egress_reaches_ipv4',
  'data_plane.egress_reaches_ipv6',
  'data_plane.egress_closed_without_internet_access',
  'data_plane.egress_allows_only_allow_out',
  'data_plane.egress_denies_a_denied_address',
  'data_plane.egress_deny_all_by_internet_access_reaches_only_allow_out',
  'data_plane.egress_allows_only_an_ipv6_allow_out',
  'data_plane.egress_denies_a_denied_ipv6_address',
  'volumes.a_volume_is_mounted',
  'volumes.a_volume_takes_its_access',
  'volumes.a_volume_is_mounted_again_after_a_resume',
  'volumes.a_cached_volume_keeps_its_bounds_and_its_mapped_stores_through_a_pause',
  'volumes.a_hold_budget_past_its_bound',
  'daemon.a_daemon_that_ends_is_replaced',
  'daemon.a_daemon_that_hangs_is_replaced',
  'daemon.a_daemon_nobody_talks_to_rests',
  'daemon.a_daemon_that_ends_at_rest_is_replaced',
  'daemon.a_ticket_ends_at_its_time',
  'data_plane.files_carry_metadata',
])

// What the Python suite has and this one neither has nor leaves to it, and the other way round.
function drift() {
  const python = new Set()
  for (const suite of ['control_plane', 'translation', 'data_plane', 'daemon', 'volumes']) {
    const text = readFileSync(join(HERE, '..', `test_${suite}.py`), 'utf8')
    for (const [, name] of text.matchAll(/^def case_(\w+)\(/gm)) python.add(`${suite}.${name}`)
  }
  const here = new Set([...cases.keys(), ...CELLS_OWN])
  return [...python].filter((name) => !here.has(name)).concat([...here].filter((name) => !python.has(name)))
}

// ---------------------------------------------------------------- the run

async function runCase({ needs, body }) {
  const lacking = needs.filter((name) => !HAS.has(name))
  if (lacking.length) return ['skip', `needs ${lacking.join(', ')}`]
  const started = performance.now()
  let [verdict, detail] = ['ok', '']
  try {
    await body()
  } catch (error) {
    verdict = 'FAIL'
    detail = error instanceof Failed ? error.message : `${error.constructor?.name}: ${error.message}`
  }
  const unkilled = await reap()
  if (unkilled.length) {
    verdict = 'FAIL'
    detail = [detail, `sandboxes it made were not killed: ${unkilled.join(', ')}`].filter(Boolean).join('; ')
  }
  if (verdict === 'ok') detail = `${((performance.now() - started) / 1000).toFixed(1)} s`
  return [verdict, detail.split(/\s+/).join(' ')]
}

alsoNeeds('control_plane.create_from_the_snapshot_template', 'snapshot')
alsoNeeds('control_plane.an_archived_sandbox_is_paused', 'native-api', 'archive')
alsoNeeds('translation.a_create_restores_a_ready_startup_snapshot', 'snapshot')
const drifted = drift()
if (drifted.length) refuse(`the two suites do not have the same cases: ${drifted.join(', ')}`)
const at = process.argv.indexOf('--only')
const only = at > 0 ? process.argv[at + 1] : ''
const counts = { ok: 0, skip: 0, FAIL: 0 }
console.log(`e2b js conformance: e2b@${INSTALLED} against ${API_URL}, domain ${DOMAIN}`)
for (const [name, body] of cases) {
  if (!name.includes(only)) continue
  const [verdict, detail] = await runCase(body)
  counts[verdict] += 1
  console.log(`${verdict.padEnd(4)} ${name}${detail ? `: ${detail}` : ''}`)
}
const ran = counts.ok + counts.FAIL
console.log(`e2b js conformance: ${counts.ok} of ${ran} cases passed (${counts.skip} skipped; e2b@${INSTALLED})`)
if (only) console.log('partial run')
process.exit(ran > 0 && counts.FAIL === 0 ? 0 : 1)
