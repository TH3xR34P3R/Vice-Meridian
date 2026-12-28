import assert from 'node:assert/strict'
import test from 'node:test'
import { readFileSync } from 'node:fs'
import { buildThemeForPreset, detectActivePreset, resolveEffectiveTokens, getPreset, THEME_TOKENS } from '../src/palette.ts'

test('Sunset round trips as an editable color set on stock Obsidian', () => {
  const theme = buildThemeForPreset('sunset')
  assert.equal(theme.preset, 'obsidian')
  assert.equal(detectActivePreset(theme), 'sunset')
  assert.deepEqual(resolveEffectiveTokens(theme), getPreset('sunset').tokens)
  assert.deepEqual(Object.keys(theme.colors).sort(), THEME_TOKENS.map(t=>t.key).sort())
  theme.colors.accent = '#fff123'
  assert.equal(detectActivePreset(theme), 'obsidian')
  assert.equal(resolveEffectiveTokens(theme).accent, '#fff123')
})

test('local header drops defunct actions and checks selected core', () => {
  const s = readFileSync(new URL('../src/shell.ts', import.meta.url), 'utf8')
  assert.doesNotMatch(s, /data-link="(website|fluxer|kofi)"/)
  assert.match(s, /local_core_build/)
  assert.match(s, /state.config.paths.larpExe !== larpExe/)
})
