import assert from 'node:assert/strict'
import test from 'node:test'
import { Script } from 'node:vm'
import ts from 'typescript'
import { runtimeHighlights, segmentedTitleControls } from '../src/controls.ts'
import { runtimePlan } from '../src/runtimePlan.ts'
import { launcherScript, statements } from './launcher-source.mjs'

// Exercise the real plan, scheduler, status/install IPC handlers and Play path.
// No launcher, network, file writes or wall-clock timers are used.
const names = ['eligible', 'candidates', 'automaticRuntimeIds', 'createRuntimeAuto', 'selectedRuntimes', 'settingValue',
  'isNvidiaGpu', 'vendor', 'installRuntimeIds', 'finishRuntimeInstall', 'refreshRuntimes', 'runRuntimeAction',
  'launchProcess', 'isBusyProcess', 'requiredSetupFailure', 'saveConfig', 'isLaunchModified']
const functions = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(functions.length, names.length)
const script = new Script(launcherScript(functions.map(node => node.getText().replace(/^export /, '')).join('\n')))
const tick = () => new Promise(resolve => setImmediate(resolve))

function fixture(missing = ['streamline']) {
  const timers = new Map()
  let serial = 0
  const launch = { dlssInt8: 'off', useMfgUnlocker: true, mfgUnlocker: '', autoRuntimes: true }
  const s = {
    esc: String, confirmAction: async () => true, calls: [], warnings: [], progress: [], batches: [], runtimeBusy: false, backendText: String, runtimeHighlights, runtimePlan,
    config: { launch, paths: { larpExe: 'fixture.exe' }, activeProfile: 'Default' },
    boot: { defaultLaunch: { ...launch }, platform: { agility: true, core: 'fixture.exe', runtimeDir: 'fixture' } },
    hardware: { vendorId: 0x10de, arch: 'ada' }, hardwarePending: false,
    runtimesChecked: true, runtimeRequest: 0, tab: 'Play', settingsLoaded: true,
    packages: ['agility', 'sdl', 'dlss', 'dlss-rr', 'dlss-latewarp', 'dlss-int8', 'dlss-nr', 'dlss-nr-compat',
      'fsr', 'xess', 'streamline', 'mfg'].map(id => ({ id, title: id, status: missing.includes(id) ? 'Missing' : 'Verified' })),
    values: { frame_generation: '2x' }, pendingSettingWrites: {}, configQueue: Promise.resolve(), savingCount: 0,
    structuredClone, updateSyncPill() {}, pathsReady: () => true, flushPendingWrites: async () => {}, telemetry: {},
    updateChrome() { s.progress.push(s.runtimeProgress?.id) },
    drawRuntimeProgress() {}, updateQuickGraphics() {}, updateFactsBar() {},
    t: (key, value) => key.replace('{0}', value),
    setNotice(text, error) {
      s.notice = text && { text, error }
      if (error) s.warnings.push(text)
    },
    window: {
      clearTimeout(id) { timers.delete(id) },
      setTimeout(fn, delay) { assert.ok(delay >= 1000 && delay <= 30000); timers.set(++serial, fn); return serial },
    },
    async fire() {
      assert.ok(timers.size <= 1)
      for (const [id, fn] of [...timers]) { timers.delete(id); fn() }
      await tick()
    },
    async invoke(command, args) {
      if (command === 'begin_runtime_batch') {
        assert.equal(args.automatic, !s.runtimeBusy)
        return ++serial
      }
      if (command === 'cancel_runtime_batch') {
        assert.equal(args.batch, s.batches.at(-1))
        s.cancel?.()
        return
      }
      s.calls.push(command === 'install_runtimes' ? args.id : command)
      if (command === 'runtime_status') return { packages: s.packages, mismatch: null }
      if (command === 'install_runtimes') {
        assert.equal(s.runtimeBusy, !args.automatic)
        if (args.automatic) {
          assert.ok(s.runtimeAuto.active)
          assert.ok(args.batch > 0)
          s.batches.push(args.batch)
        }
        assert.equal(s.runtimeProgress.id, args.id)
        await s.download?.(args)
        return s.packages.map(pkg => pkg.id === args.id ? { ...pkg, status: 'Verified' } : pkg)
      }
      if (command === 'save_config') { s.saved = args.config; return }
      assert.equal(command, 'start_process')
      assert.equal(s.runtimeBusy, false)
    },
  }
  script.runInNewContext(s)
  s.runtimeAuto = s.createRuntimeAuto()
  s.start = async () => { s.runtimeAuto.start(Promise.resolve()); await tick() }
  s.ids = trigger => Array.from(s.automaticRuntimeIds(trigger, s, s.selectedRuntimes().pending))
  return s
}

test('all triggers use the recommended vendor stack and exclude optional and experimental packages', () => {
  const s = fixture()
  s.packages.forEach(pkg => { pkg.status = 'Missing' })
  for (const trigger of ['startup', 'change', 'play']) {
    assert.deepEqual(s.ids(trigger), ['agility', 'sdl', 'dlss', 'streamline'])
  }
  s.values.frame_generation = '4x'
  assert.ok(s.ids('play').includes('mfg'))
  s.config.launch.useMfgUnlocker = false
  assert.ok(!s.ids('play').includes('mfg'))
  s.config.launch.useMfgUnlocker = true
  s.config.launch.mfgUnlocker = 'custom.dll'
  assert.ok(!s.ids('play').includes('mfg'))
  // RTX 30 with FSR and frame generation off: no unlocker or Streamline is requested.
  Object.assign(s.values, { upscaler: 'fsr', frame_generation: 'off' })
  s.hardware = { vendorId: 0x10de, arch: 'ampere' }
  assert.deepEqual(s.ids('play'), ['agility', 'sdl', 'fsr'])
  s.config.launch.mfgUnlocker = ''
  assert.deepEqual(s.ids('play'), ['agility', 'sdl', 'fsr'])
  s.values.neural_rendering = 'on'
  assert.deepEqual(s.ids('play'), ['agility', 'sdl', 'fsr'])
  s.config.launch.dlssInt8 = 'm-int8'
  assert.deepEqual(s.ids('play'), ['agility', 'sdl', 'fsr', 'streamline', 'dlss-int8'].sort((a, b) =>
    s.packages.findIndex(p => p.id === a) - s.packages.findIndex(p => p.id === b)))
  s.config.launch.dlssInt8 = 'off'
  Object.assign(s.values, { upscaler: 'default', frame_generation: '4x' })
  s.hardware = { vendorId: 0x1002, gpu: 'AMD Radeon RX 7900 XT' }
  assert.deepEqual(s.ids('play'), ['agility', 'sdl', 'fsr'])
  s.config.linux = { pins: {} }
  s.boot.platform.agility = false
  assert.deepEqual(s.ids('startup'), ['sdl', 'fsr'])
  s.config.linux.fsr = '/custom'
  assert.deepEqual(s.ids('play'), ['sdl'])
  s.boot.platform.runtimeDir = null
  assert.deepEqual(s.ids('change'), [])
})

test('a saved Frame Warp preference only schedules Latewarp for compatible settings', () => {
  const s = fixture(['dlss-latewarp'])
  s.hardware = { vendorId: 0x10de, arch: 'ampere' }
  s.config.launch.dlssInt8 = 'auto-precision'
  Object.assign(s.values, { frame_warp: 'on', upscaler: 'off' })
  assert.deepEqual(s.ids('startup'), [])
  assert.ok(s.selectedRuntimes().optional.some(pkg => pkg.id === 'dlss-latewarp'))
  for (const alternate of ['fsr', 'xess']) {
    Object.assign(s.values, { upscaler: alternate, frame_generator: alternate, frame_generation: '2x' })
    assert.deepEqual(s.ids('play'), [])
    for (const rate of ['default', 'off']) {
      s.values.frame_generation = rate
      assert.deepEqual(s.ids('change'), ['dlss-latewarp'])
    }
    for (const generator of ['default', 'dlss']) {
      s.values.frame_generator = generator
      for (const { value } of segmentedTitleControls.frame_generation) {
        s.values.frame_generation = value
        assert.deepEqual(s.ids('play'), ['dlss-latewarp'])
      }
    }
  }
  s.hardware = { vendorId: 0x1002, arch: 'rdna3' }
  Object.assign(s.values, { upscaler: 'fsr', frame_generation: 'off' })
  assert.deepEqual(s.ids('change'), [])
  assert.equal(s.values.frame_warp, 'on')
})

test('suppresses busy, unchecked and unavailable installs, including shader and game processes', () => {
  for (const guard of [{ runtimeBusy: true }, { setupBusy: 'checking' }, { updateInstalling: true },
    { runtimesChecked: false }, { runtimeLoading: true }, { hardwarePending: true }, { hardware: undefined },
    ...['play', 'shaders'].map(kind => ({ process: { active: true, kind } }))]) {
    const s = Object.assign(fixture(), guard)
    for (const trigger of ['startup', 'change', 'play']) assert.deepEqual(s.ids(trigger), [])
  }
  const s = fixture()
  s.starting = true
  assert.deepEqual(s.ids('startup'), [])
  assert.deepEqual(s.ids('play'), ['streamline'])
  s.config.paths.larpExe = ''
  assert.deepEqual(s.ids('play'), [])
})

test('manual installs remain available after opt-out and a late reply cannot replace a new folder’s status', async () => {
  const s = fixture(['streamline', 'dlss-nr'])
  s.config.launch.autoRuntimes = false
  let release
  s.download = ({ automatic }) => {
    assert.equal(automatic, false)
    return new Promise(resolve => { release = resolve })
  }
  const manual = s.runRuntimeAction('dlss-nr')
  await tick()
  s.config.paths.larpExe = 'another.exe'
  s.runtimeRequest++
  release()
  await manual
  assert.deepEqual(s.calls, ['dlss-nr'])
  assert.equal(s.packages.find(pkg => pkg.id === 'dlss-nr').status, 'Missing')
  assert.equal(s.runtimeProgress, undefined)
})

test('manual install all shares one manual deadline across IPC calls', async () => {
  const s = fixture(['dlss', 'streamline'])
  s.config.launch.autoRuntimes = false
  const batches = []
  s.download = ({ batch }) => batches.push(batch)
  await s.runRuntimeAction('all')
  assert.deepEqual(s.calls, ['dlss', 'streamline'])
  assert.ok(batches[0] > 0)
  assert.equal(batches[0], batches[1])
})

test('startup, editing and Play cannot request a download even with legacy autoRuntimes enabled', async () => {
  const s = fixture(['dlss'])
  s.confirmAction = () => assert.fail('unexpected dialog')
  for (const trigger of ['startup','change','play']) await s.installRuntimeIds(['dlss'], trigger)
  assert.deepEqual(s.calls, [])
})
test('rejecting a named batch sends no install or status requests', async () => {
  const s = fixture(['dlss','streamline'])
  let body
  s.confirmAction = async (_,message) => { body = message; return false }
  await s.runRuntimeAction('all')
  assert.match(body, /dlss/)
  assert.match(body, /streamline/)
  assert.deepEqual(s.calls, [])
  assert.equal(s.runtimeBusy, false)
})
test('a folder change or game launch invalidates approval', async () => {
  for (const change of [s=>{s.config.paths.larpExe='other.exe'},s=>{s.starting=true}]) {
    const s = fixture(['dlss'])
    s.confirmAction = async () => { change(s); return true }
    await s.runRuntimeAction('dlss')
    assert.deepEqual(s.calls, [])
  }
})
