import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { t } from '../src/i18n.ts'

test('display templates use current branding while paths and user labels survive', () => {
  assert.equal(t('VODKA core'), 'Vice Meridian core')
  assert.equal(t('Extract vodka-win64.zip'), 'Extract Vice-Meridian-R1.4-full.zip')
  assert.equal(t('Choose vodka.exe'), 'Choose ViceMeridianCore.exe')
  assert.equal(t('VODKA {0}', 'D:\\VODKA\\vodka.exe'), 'Vice Meridian D:\\VODKA\\vodka.exe')
  assert.equal(t('{0}', 'VODKA profile'), 'VODKA profile')
})
test('portable version page and crash panel keep only local actions', () => {
  const read = name => readFileSync(new URL('../src/'+name, import.meta.url),'utf8')
  const version = read('pages/settings/rows.ts').split("case 'version':")[1].split("case 'experimental':")[0]
  assert.match(version,/Vice Meridian<\/h2>/)
  assert.doesNotMatch(version,/R\d+\.\d+|appVersion/)
  assert.match(version,/Manual updates only/)
  assert.doesNotMatch(version,/check-update|previous-versions|open-link/)
  assert.match(read('pages/crash-card.ts'),/copy-diagnostics/)
  assert.doesNotMatch(read('pages/crash-card.ts'),/report-issue/)
})

test('portable build has no update commands or automatic runtime startup', () => {
  const read = name => readFileSync(new URL('../'+name, import.meta.url),'utf8')
  const backend = read('src-tauri/src/main.rs')
  assert.doesNotMatch(backend,/check_mod_update|link_mod,|larpcity-releases|check_for_updates/)
  assert.match(backend,/if automatic \|\| id.is_none\(\)/)
  assert.doesNotMatch(read('src/main.ts'),/createRuntimeAuto|runtimeAuto\?\.start/)
  assert.doesNotMatch(read('src/pages/settings/rows.ts'),/autoRuntimes/)
  const install = read('src/pages/system.ts').split('async function installRuntimeIds')[1].split('async function runRuntimeAction')[0]
  assert.match(install,/if \(trigger\) return/)
  assert.match(install,/if \(!await confirmAction[\s\S]+return[\s\S]+install_runtimes/)
  assert.match(install,/automatic: false/)
})
