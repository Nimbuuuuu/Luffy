import type { BackendPresetId, PresetId, Theme, Values } from './types'

export interface ThemeTokenMeta {
  key: string
  label: string
  group: 'core' | 'detail'
}

export interface PalettePreset {
  id: PresetId
  backendPreset: BackendPresetId
  name: string
  tagline: string
  scheme: 'dark' | 'light'
  tokens: Record<string, string>
}

export const THEME_TOKENS: ThemeTokenMeta[] = [
  { key: 'bg', label: 'Base', group: 'core' },
  { key: 'surface', label: 'Surface', group: 'core' },
  { key: 'fg', label: 'Text', group: 'core' },
  { key: 'accent', label: 'Accent', group: 'core' },
  { key: 'bg-elevated', label: 'Panel', group: 'detail' },
  { key: 'surface-hover', label: 'Surface Hover', group: 'detail' },
  { key: 'border', label: 'Hairline', group: 'detail' },
  { key: 'border-strong', label: 'Strong Border', group: 'detail' },
  { key: 'fg-muted', label: 'Muted Text', group: 'detail' },
  { key: 'fg-subtle', label: 'Subtle Text', group: 'detail' },
  { key: 'accent-fg', label: 'Accent Text', group: 'detail' },
  { key: 'ok', label: 'Ready / OK', group: 'detail' },
  { key: 'warn', label: 'Caution', group: 'detail' },
  { key: 'danger', label: 'Error', group: 'detail' },
]

export const CORE_TOKEN_KEYS = ['bg', 'surface', 'fg', 'accent'] as const

export const PALETTE_PRESETS: PalettePreset[] = [
  {
    id: 'ember',
    backendPreset: 'ember',
    name: 'Ember',
    tagline: 'Cool neutral dark',
    scheme: 'dark',
    tokens: {
      bg: '#10171a',
      'bg-elevated': '#151e21',
      surface: '#202b2f',
      'surface-hover': '#2d3b3f',
      border: '#2b393c',
      'border-strong': '#4b5b60',
      fg: '#f0f4f4',
      'fg-muted': '#b0bfc3',
      'fg-subtle': '#92a5aa',
      accent: '#c5f36e',
      'accent-fg': '#14200b',
      ok: '#c5f36e',
      warn: '#fbbf24',
      danger: '#f87171',
    },
  },
  {
    id: 'obsidian',
    backendPreset: 'obsidian',
    name: 'Obsidian',
    tagline: 'Deep matte black',
    scheme: 'dark',
    tokens: {
      bg: '#0c0c0c',
      'bg-elevated': '#121212',
      surface: '#181818',
      'surface-hover': '#222222',
      border: '#262626',
      'border-strong': '#3e3e3e',
      fg: '#f2f2f2',
      'fg-muted': '#a3a3a3',
      'fg-subtle': '#6e6e6e',
      accent: '#f5f5f5',
      'accent-fg': '#0c0c0c',
      ok: '#7fa68a',
      warn: '#bfa06c',
      danger: '#bf7575',
    },
  },
  {
    id: 'paper',
    backendPreset: 'paper',
    name: 'Paper',
    tagline: 'Warm editorial white',
    scheme: 'light',
    tokens: {
      bg: '#f7f6f3',
      'bg-elevated': '#fdfdfc',
      surface: '#efede8',
      'surface-hover': '#e5e2db',
      border: '#dedbd4',
      'border-strong': '#b5b0a6',
      fg: '#141413',
      'fg-muted': '#52504c',
      'fg-subtle': '#827f78',
      accent: '#141413',
      'accent-fg': '#fdfdfc',
      ok: '#3f6b4b',
      warn: '#8f6c2e',
      danger: '#943d3d',
    },
  },
  {
    id: 'zinc',
    backendPreset: 'zinc',
    name: 'Zinc',
    tagline: 'Cool neutral dark',
    scheme: 'dark',
    tokens: {
      bg: '#18181b',
      'bg-elevated': '#1f1f23',
      surface: '#27272c',
      'surface-hover': '#313138',
      border: '#32323a',
      'border-strong': '#4d4d59',
      fg: '#f4f4f6',
      'fg-muted': '#a1a1aa',
      'fg-subtle': '#71717a',
      accent: '#f4f4f6',
      'accent-fg': '#18181b',
      ok: '#7ea68d',
      warn: '#c2a46e',
      danger: '#c2787c',
    },
  },
  {
    id: 'chalk',
    backendPreset: 'chalk',
    name: 'Chalk',
    tagline: 'Crisp studio gray',
    scheme: 'light',
    tokens: {
      bg: '#e6e6e4',
      'bg-elevated': '#f0f0ee',
      surface: '#dcdcd9',
      'surface-hover': '#d0d0cc',
      border: '#c4c4c0',
      'border-strong': '#92928d',
      fg: '#171717',
      'fg-muted': '#4a4a48',
      'fg-subtle': '#72726f',
      accent: '#1a1a1a',
      'accent-fg': '#f5f5f3',
      ok: '#386144',
      warn: '#876428',
      danger: '#8c3838',
    },
  },
  {
    id: 'ink',
    backendPreset: 'obsidian',
    name: 'Ink',
    tagline: 'Pure high-contrast B&W',
    scheme: 'dark',
    tokens: {
      bg: '#000000',
      'bg-elevated': '#080808',
      surface: '#111111',
      'surface-hover': '#1d1d1d',
      border: '#2c2c2c',
      'border-strong': '#686868',
      fg: '#ffffff',
      'fg-muted': '#c2c2c2',
      'fg-subtle': '#808080',
      accent: '#ffffff',
      'accent-fg': '#000000',
      ok: '#ffffff',
      warn: '#b8b8b8',
      danger: '#ffffff',
    },
  },
]

const HEX_RE = /^#[\da-f]{6}$/i

export function isValidHex(value: string): boolean {
  return HEX_RE.test(value.trim())
}

export function normalizeHex(value: string): string {
  return value.trim().toLowerCase()
}

export function getPreset(id: PresetId): PalettePreset {
  return PALETTE_PRESETS.find(preset => preset.id === id) ?? PALETTE_PRESETS[0]
}

const INK_PRESET = getPreset('ink')

function matchesPresetColors(colors: Values, preset: PalettePreset): boolean {
  return THEME_TOKENS.every(({ key }) => {
    const actual = colors[key]
    return typeof actual === 'string' && actual.toLowerCase() === preset.tokens[key].toLowerCase()
  })
}

export function detectActivePreset(theme: Theme): PresetId {
  if (theme.preset === 'obsidian' && matchesPresetColors(theme.colors, INK_PRESET)) {
    return 'ink'
  }
  const found = PALETTE_PRESETS.find(
    preset => preset.id !== 'ink' && preset.backendPreset === theme.preset,
  )
  return found ? found.id : 'ember'
}

export function hasCustomTokenOverrides(theme: Theme): boolean {
  const active = detectActivePreset(theme)
  if (active === 'ink') return false
  return Object.keys(theme.colors).length > 0
}

export const BRAND_LAYOUT_DEFAULTS = {
  brandTitle: 'Luffy',
  brandSubtitle: 'by Nimbu',
  heroTitle: 'Luffy',
  logoMode: 'default' as const,
  customLogoPath: '',
  logoSize: 34,
  logoShape: 'rounded' as const,
  heroImageMode: 'default' as const,
  customHeroPath: '',
  heroHeight: 'normal' as const,
  heroDim: 55,
  cornerStyle: 'soft' as const,
  density: 'normal' as const,
  railWidth: 204,
  sidebarGlow: true,
}

export function normalizeTheme(theme?: Partial<Theme> | null): Theme {
  return {
    preset: theme?.preset ?? 'ember',
    colors: theme?.colors ? { ...theme.colors } : {},
    brandTitle: theme?.brandTitle ?? BRAND_LAYOUT_DEFAULTS.brandTitle,
    brandSubtitle: theme?.brandSubtitle ?? BRAND_LAYOUT_DEFAULTS.brandSubtitle,
    heroTitle: theme?.heroTitle ?? BRAND_LAYOUT_DEFAULTS.heroTitle,
    logoMode: theme?.logoMode ?? BRAND_LAYOUT_DEFAULTS.logoMode,
    customLogoPath: theme?.customLogoPath ?? BRAND_LAYOUT_DEFAULTS.customLogoPath,
    logoSize: theme?.logoSize ?? BRAND_LAYOUT_DEFAULTS.logoSize,
    logoShape: theme?.logoShape ?? BRAND_LAYOUT_DEFAULTS.logoShape,
    heroImageMode: theme?.heroImageMode ?? BRAND_LAYOUT_DEFAULTS.heroImageMode,
    customHeroPath: theme?.customHeroPath ?? BRAND_LAYOUT_DEFAULTS.customHeroPath,
    heroHeight: theme?.heroHeight ?? BRAND_LAYOUT_DEFAULTS.heroHeight,
    heroDim: theme?.heroDim ?? BRAND_LAYOUT_DEFAULTS.heroDim,
    cornerStyle: theme?.cornerStyle ?? BRAND_LAYOUT_DEFAULTS.cornerStyle,
    density: theme?.density ?? BRAND_LAYOUT_DEFAULTS.density,
    railWidth: theme?.railWidth ?? BRAND_LAYOUT_DEFAULTS.railWidth,
    sidebarGlow: theme?.sidebarGlow ?? BRAND_LAYOUT_DEFAULTS.sidebarGlow,
  }
}

export function buildThemeForPreset(id: PresetId, base?: Partial<Theme>): Theme {
  const preset = getPreset(id)
  return normalizeTheme({
    ...base,
    preset: preset.backendPreset,
    colors: id === 'ink' ? { ...preset.tokens } : {},
  })
}

export function resolveEffectiveTokens(theme: Theme): Record<string, string> {
  const active = detectActivePreset(theme)
  const base = getPreset(active).tokens
  const resolved: Record<string, string> = { ...base }
  for (const { key } of THEME_TOKENS) {
    const override = theme.colors[key]
    if (override && isValidHex(override)) {
      resolved[key] = normalizeHex(override)
    }
  }
  return resolved
}

export function contrastInkForHex(hex: string): string {
  const clean = hex.replace('#', '')
  const r = Number.parseInt(clean.slice(0, 2), 16)
  const g = Number.parseInt(clean.slice(2, 4), 16)
  const b = Number.parseInt(clean.slice(4, 6), 16)
  const luminance = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255
  return luminance > 0.54 ? '#0c0c0c' : '#ffffff'
}

export function applyThemeToDocument(rawTheme: Theme): void {
  const theme = normalizeTheme(rawTheme)
  const root = document.documentElement
  const active = detectActivePreset(theme)
  root.dataset.theme = active
  const resolved = resolveEffectiveTokens(theme)
  for (const { key } of THEME_TOKENS) {
    const custom = theme.colors[key]
    if (custom && isValidHex(custom)) {
      root.style.setProperty('--' + key, normalizeHex(custom))
    } else if (active === 'ink') {
      root.style.setProperty('--' + key, resolved[key])
    } else {
      root.style.removeProperty('--' + key)
    }
  }

  const corners = theme.cornerStyle === 'sharp'
    ? { r: '2px', rin: '2px', md: '4px' }
    : theme.cornerStyle === 'round'
      ? { r: '14px', rin: '10px', md: '16px' }
      : { r: '8px', rin: '6px', md: '10px' }
  root.style.setProperty('--r', corners.r)
  root.style.setProperty('--r-in', corners.rin)
  root.style.setProperty('--radius-xs', corners.rin)
  root.style.setProperty('--radius-sm', corners.r)
  root.style.setProperty('--radius-md', corners.md)

  const railWidth = Math.min(268, Math.max(176, Number(theme.railWidth) || 204))
  root.style.setProperty('--rail-width', `${railWidth}px`)

  const logoSize = Math.min(56, Math.max(20, Number(theme.logoSize) || 34))
  root.style.setProperty('--logo-size', `${logoSize}px`)
  const logoRadius = theme.logoShape === 'circle' ? '50%' : theme.logoShape === 'square' ? '3px' : '9px'
  root.style.setProperty('--logo-radius', logoRadius)

  const heroMinH = theme.heroHeight === 'compact' ? '220px' : theme.heroHeight === 'tall' ? '400px' : '304px'
  root.style.setProperty('--hero-min-h', heroMinH)
  const heroDim = Math.min(90, Math.max(0, Number(theme.heroDim ?? 55)))
  root.style.setProperty('--hero-dim', `${heroDim}%`)

  root.dataset.density = theme.density
  root.dataset.heroHeight = theme.heroHeight
  root.dataset.glow = theme.sidebarGlow ? 'on' : 'off'
}

export function formatCssTokensSnippet(theme: Theme): string {
  const active = getPreset(detectActivePreset(theme))
  const resolved = resolveEffectiveTokens(theme)
  const lines = THEME_TOKENS.map(({ key }) => `  --${key}: ${resolved[key]};`)
  return `/* Luffy Launcher — ${active.name} Palette */\n:root {\n  color-scheme: ${active.scheme};\n${lines.join('\n')}\n}\n`
}
