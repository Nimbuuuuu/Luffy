import { invoke } from '@tauri-apps/api/core'
import { open, save } from '@tauri-apps/plugin-dialog'
import { icons } from './controls'
import { esc } from './ui'
import type { Config } from './types'

export type ValidatorPage =
  | 'overview'
  | 'inspector'
  | 'reference'
  | 'graphics'
  | 'rt'
  | 'pipelines'
  | 'memory'
  | 'performance'
  | 'images'
  | 'compare'
  | 'reports'

const PAGES: { id: ValidatorPage; label: string }[] = [
  { id: 'overview', label: 'Overview' },
  { id: 'inspector', label: 'Inspector' },
  { id: 'reference', label: 'Xbox Reference' },
  { id: 'graphics', label: 'Graphics' },
  { id: 'rt', label: 'Ray Tracing' },
  { id: 'pipelines', label: 'Pipelines' },
  { id: 'memory', label: 'Memory' },
  { id: 'performance', label: 'Performance' },
  { id: 'images', label: 'Image Comparison' },
  { id: 'compare', label: 'Build Comparison' },
  { id: 'reports', label: 'Reports' },
]

export interface ValidatorRunStatus {
  active: boolean
  message: string
  reportJson: string | null
  reportPath: string | null
  failed: boolean
}

export interface CaptureStatusEvent {
  capturing: boolean
  guided: boolean
  armedWaiting: boolean
  instrumented: boolean
  phase: string
  remainingSecs: number
  elapsedSecs: number
  presentmonActive: boolean
  captureDir: string
  jsonlPath: string
  csvPath: string
  warning?: string | null
  message: string
}

export interface ReportEntry {
  name: string
  path: string
  kind: string
  sizeBytes: number
  modifiedEpoch: number
}

const st = {
  page: 'overview' as ValidatorPage,
  mode: 'live' as 'standalone' | 'live' | 'reference',
  debugLayer: false,
  benchPipelines: true,
  includeMatrix: true,
  elevatePresentmon: true,
  guidedScene: 'all_120s' as 'all_120s' | 'walking' | 'driving' | 'combat' | 'dense_world',
  benchResolution: '' as '' | '1280x720' | '1920x1080' | '2560x1440' | '2560x1600' | '3840x2160',
  benchRt: 'hardware' as 'hardware' | 'off',
  benchReconstruction: '' as '' | 'native' | 'title_taau' | 'dlss_quality' | 'dlss_balanced' | 'dlss_performance',
  capturing: false,
  captureGuided: false,
  captureArmedWaiting: false,
  captureInstrumented: true,
  captureWarning: '' as string,
  capturePhase: 'idle',
  captureRemainingSecs: 0,
  captureElapsedSecs: 0,
  capturePresentmonActive: false,
  captureMsg: '',
  discovery: null as any,
  logPath: '',
  validatorLogPath: '',
  presentmonCsv: '',
  markersPath: '',
  refProfilePath: '',
  refImage: '',
  capImage: '',
  refMeta: '',
  capMeta: '',
  baselineJson: '',
  candidateJson: '',
  active: false,
  statusMsg: 'Ready — auto-discovery armed for Luffy runtime, caches & PresentMon.',
  reportPath: '' as string,
  report: null as any,
  profiles: null as any[] | null,
  imageResult: null as any,
  refPreviewUrl: '',
  capPreviewUrl: '',
  heatmapPreviewUrl: '',
  overlayOpacity: 50,
  buildDiff: null as any,
  reports: [] as ReportEntry[],
  initialized: false,
  inspArmed: false,
  inspAnomalies: true,
  inspAutoCapture: false,
  inspGpuPasses: true,
  inspHotkeys: 'bug=Ctrl+Shift+F8,rec=Ctrl+Shift+F9,scene=Ctrl+Shift+F10,bundle=Ctrl+Shift+F11',
  inspSceneLabel: '',
  inspStatus: null as any,
  inspBundle: null as any,
  inspTimer: null as number | null,
  launcherReadyMs: Math.round(performance.now()),
}

export function isValidatorActive(): boolean {
  return st.active || st.capturing
}

export function onValidatorStatusEvent(payload: ValidatorRunStatus, refreshUi: () => void, showNotice: (msg: string, err?: boolean) => void): void {
  st.active = payload.active
  st.statusMsg = payload.message
  if (payload.reportPath) st.reportPath = payload.reportPath
  if (payload.reportJson) {
    try {
      st.report = JSON.parse(payload.reportJson)
      if (st.report?.profiles) st.profiles = st.report.profiles
    } catch {
      // Ignore non-JSON stdout
    }
  }
  if (!payload.active && payload.failed) {
    showNotice(payload.message, true)
  } else if (!payload.active && payload.reportJson) {
    showNotice('Validation complete.')
  }
  void refreshValidatorReports(refreshUi)
  refreshUi()
}

export function onValidatorCaptureEvent(payload: CaptureStatusEvent, refreshUi: () => void, showNotice: (msg: string, err?: boolean) => void): void {
  st.capturing = payload.capturing
  st.captureGuided = payload.guided
  st.captureArmedWaiting = Boolean(payload.armedWaiting)
  st.captureInstrumented = payload.instrumented ?? true
  st.captureWarning = payload.warning || ''
  st.capturePhase = payload.phase
  st.captureRemainingSecs = payload.remainingSecs
  st.captureElapsedSecs = payload.elapsedSecs
  st.capturePresentmonActive = payload.presentmonActive
  st.captureMsg = payload.message
  if (payload.warning && payload.capturing) {
    showNotice(payload.warning, true)
  }
  if (!payload.capturing && payload.jsonlPath) {
    st.validatorLogPath = payload.jsonlPath
  }
  if (!payload.capturing && payload.csvPath) {
    st.presentmonCsv = payload.csvPath
  }
  if (!payload.capturing && payload.phase === 'analyzing') {
    showNotice(payload.message, !st.captureInstrumented)
  }
  refreshUi()
}

export async function ensureValidatorLoaded(cfg: Config, refreshUi: () => void): Promise<void> {
  if (st.initialized) {
    await refreshDiscovery(cfg, refreshUi)
    return
  }
  st.initialized = true
  try {
    const [profiles, reports, disc] = await Promise.all([
      invoke<any[]>('validator_profiles', {
        larpExe: cfg.paths.larpExe || '',
        referenceProfile: st.refProfilePath || null,
      }).catch(() => null),
      invoke<ReportEntry[]>('validator_list_reports').catch(() => []),
      invoke<any>('validator_auto_discover', { config: cfg }).catch(() => null),
    ])
    if (profiles) st.profiles = profiles
    st.reports = reports
    if (disc) st.discovery = disc
    if (!st.report) {
      const latestJson = reports.find(r => r.kind === 'json' && r.name.startsWith('luffy-val-'))
      if (latestJson) {
        const text = await invoke<string>('validator_read_text', { path: latestJson.path }).catch(() => '')
        if (text) {
          st.report = JSON.parse(text)
          st.reportPath = latestJson.path
          if (st.report?.profiles) st.profiles = st.report.profiles
          st.statusMsg = `Loaded saved report: ${latestJson.name}`
        }
      }
    }
  } catch {
    // Render cleanly even if binaries aren't built yet
  }
  refreshUi()
}

async function refreshDiscovery(cfg: Config, refreshUi: () => void): Promise<void> {
  try {
    st.discovery = await invoke<any>('validator_auto_discover', { config: cfg })
  } catch {
    // Keep last discovery
  }
  if (st.page === 'inspector') {
    await refreshInspector(cfg, refreshUi, true)
    return
  }
  refreshUi()
}

async function refreshInspector(cfg: Config, refreshUi: () => void, forceRender = false): Promise<void> {
  try {
    const res = await invoke<any>('validator_inspector_status', { config: cfg })
    st.inspStatus = res
    if (res?.armConfig && !st.inspArmed && res.armConfig.armed) {
      st.inspArmed = true
    }
  } catch {
    // Keep previous Inspector status
  }
  const activeTag = document.activeElement?.tagName
  const editingInput = activeTag === 'INPUT' || activeTag === 'TEXTAREA' || activeTag === 'SELECT'
  if (forceRender || !editingInput) {
    refreshUi()
  }
}

function syncInspectorPolling(cfg: Config, refreshUi: () => void): void {
  if (st.page === 'inspector') {
    if (st.inspTimer === null) {
      st.inspTimer = window.setInterval(() => {
        if (st.page !== 'inspector') {
          if (st.inspTimer !== null) {
            clearInterval(st.inspTimer)
            st.inspTimer = null
          }
          return
        }
        void refreshInspector(cfg, refreshUi)
      }, 1500)
    }
  } else if (st.inspTimer !== null) {
    clearInterval(st.inspTimer)
    st.inspTimer = null
  }
}

async function refreshValidatorReports(refreshUi: () => void): Promise<void> {
  try {
    st.reports = await invoke<ReportEntry[]>('validator_list_reports')
  } catch {
    st.reports = []
  }
  refreshUi()
}

function badge(status: string): string {
  const s = (status || 'unknown').toLowerCase()
  const label = s === 'verified_console_measurement'
    ? 'verified console'
    : s === 'luffy_runtime_setting'
      ? 'luffy setting'
      : status
  return `<span class="val-badge ${esc(s)}">${esc(label)}</span>`
}

function fmtOpt(val: number | null | undefined, suffix = '', digits = 2): string {
  return typeof val === 'number' && Number.isFinite(val) ? `${val.toFixed(digits)}${suffix}` : 'Unverified'
}

export function renderValidator(cfg: Config): string {
  const tabsHtml = PAGES.map(
    p => `<button type="button" class="underline-tab" role="tab" data-val-page="${p.id}" aria-selected="${st.page === p.id}">${esc(p.label)}</button>`,
  ).join('')

  const body = (() => {
    switch (st.page) {
      case 'overview': return renderOverview(cfg)
      case 'inspector': return renderInspector(cfg)
      case 'reference': return renderReference()
      case 'graphics': return renderGraphics()
      case 'rt': return renderRayTracing()
      case 'pipelines': return renderPipelines()
      case 'memory': return renderMemory()
      case 'performance': return renderPerformance()
      case 'images': return renderImages()
      case 'compare': return renderBuildCompare()
      case 'reports': return renderReports()
    }
  })()

  return `
    <div class="val-shell">
      <div class="val-toolbar">
        <div class="val-toolbar-group">
          ${st.capturing ? `
          <button type="button" class="btn primary sm" data-val-action="stop-capture">
            ${icons.stop}<span>Stop Capture &amp; Analyze</span>
          </button>` : `
          <button type="button" class="btn primary sm" data-val-action="start-capture"${st.active ? ' disabled' : ''}>
            ${icons.play}<span>Start Auto Capture</span>
          </button>
          <button type="button" class="btn sm" data-val-action="start-guided-120"${st.active ? ' disabled' : ''}>
            ${icons.spark}<span>Guided 120s Benchmark</span>
          </button>`}
          <button type="button" class="btn sm" data-val-action="start"${st.active || st.capturing ? ' disabled' : ''}>
            ${icons.check}<span>${st.active ? 'Validating…' : 'Run Validator'}</span>
          </button>
          <button type="button" class="btn sm" data-val-action="stop"${!st.active ? ' disabled' : ''}>
            ${icons.stop}<span>Stop Test</span>
          </button>
          <button type="button" class="btn sm" data-val-action="export-bundle">
            ${icons.download}<span>Export Diagnostic Bundle (.zip)</span>
          </button>
          <button type="button" class="btn sm" data-val-page="compare">
            ${icons.refresh}<span>Compare Builds</span>
          </button>
        </div>
        <span class="readiness-pill">
          <span class="dot ${st.active || st.capturing ? 'live' : st.report ? (st.report.graphics?.failed > 0 || st.report.performance?.status === 'fail' ? 'warn' : 'ok') : 'hollow'}"></span>
          <span>${esc(st.capturing ? st.captureMsg : st.statusMsg)}</span>
        </span>
      </div>

      ${st.capturing ? `
      <div class="val-capture-bar">
        <div>
          <b>${st.captureArmedWaiting ? 'Armed — Waiting for Play / World Entry' : st.captureGuided ? `Guided 120s Benchmark (${st.captureRemainingSecs}s left)` : `Live Auto Capture (${st.captureElapsedSecs}s)`}</b>
          <div class="val-kpi-sub">Active Phase: <b>${esc(st.capturePhase)}</b> · PresentMon ETW: ${st.capturePresentmonActive ? 'Active' : 'JSONL Fallback'} · Telemetry: ${st.captureInstrumented ? 'Instrumented' : '<b style="color:#ff6262">UNINSTRUMENTED (Missing GPU Passes)</b>'}</div>
          ${st.captureWarning ? `<div class="val-kpi-sub" style="color:#ff6262;margin-top:4px"><b>${esc(st.captureWarning)}</b></div>` : ''}
        </div>
        <div class="val-marker-row">
          <span style="font-size:11.5px;color:var(--fg-muted)">Manual Scene Markers:</span>
          ${(['menus', 'loading_screens', 'cutscenes', 'walking', 'driving', 'combat', 'dense_world'] as const).map(m => `
            <button type="button" class="btn sm${st.capturePhase === m ? ' primary' : ''}" data-val-mark="${m}">${esc(m.replace('_', ' '))}</button>
          `).join('')}
        </div>
      </div>` : ''}

      <div class="tabs-row">
        <div class="underline-tabs" role="tablist" aria-label="Validator sections">${tabsHtml}</div>
      </div>

      <div id="val-content">${body}</div>
    </div>`
}

function renderOverview(cfg: Config): string {
  const r = st.report
  const d = st.discovery
  const g = r?.graphics
  const rt = r?.rayTracing
  const mem = r?.memory
  const perf = r?.performance
  const vramPct = mem && mem.dxgiBudgetMb > 0 ? Math.min(100, (mem.dedicatedUsedMb * 100) / mem.dxgiBudgetMb) : 0

  return `
    <div class="val-shell">
      <section class="card">
        <div class="setting-row">
          <div class="setting-info">
            <span class="setting-label">Automatic Runtime &amp; Telemetry Discovery</span>
            <p class="setting-desc">
              Runtime Process: <b>${d?.activePid ? `${esc(d.activeProcessName)} (PID ${d.activePid}) ${d.activeInstrumented ? '<span class="val-badge pass">Instrumented</span>' : '<span class="val-badge fail">No Telemetry (Close &amp; Arm Capture before Play)</span>'}` : 'Armed — start Capture/Benchmark first, then launch Play'}</b> ·
              PresentMon: <b>${d?.presentmonExe ? esc(d.presentmonKind) : 'Not detected'}</b> (${d?.presentmonCanRunDirect ? 'Direct ETW OK' : 'UAC elevation recommended'})
            </p>
            <p class="setting-desc">
              Auto Cache: <code>${esc(d?.cacheDir || cfg.paths.cacheDir || 'Not found')}</code> ·
              Auto Log: <code>${esc(d?.runtimeLog || 'None yet')}</code> ·
              Auto JSONL: <code>${esc(d?.validatorJsonl || 'Armed on next Play/Capture')}</code>
            </p>
          </div>
          <div class="setting-control-cell">
            <button type="button" class="btn sm" data-val-action="refresh-discover">${icons.refresh}<span>Re-scan</span></button>
            ${!d?.presentmonExe ? `<button type="button" class="btn sm primary" data-val-action="install-presentmon">${icons.download}<span>Install PresentMon 2.6.1</span></button>` : ''}
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <span class="setting-label">120s Benchmark &amp; Controlled Settings Override (Temporary — Does Not Alter Saved Config)</span>
            <p class="setting-desc">Baseline tests keep Frame Generation OFF. Controlled overrides inject isolated env flags into your next Play session during capture.</p>
          </div>
          <div class="setting-control-cell" style="flex-wrap:wrap;gap:6px">
            <select class="select-native" id="val-guided-scene" title="Guided 120s scene mode">
              <option value="all_120s"${st.guidedScene === 'all_120s' ? ' selected' : ''}>120s All Scenes (4×30s)</option>
              <option value="walking"${st.guidedScene === 'walking' ? ' selected' : ''}>120s Walking</option>
              <option value="driving"${st.guidedScene === 'driving' ? ' selected' : ''}>120s Driving</option>
              <option value="combat"${st.guidedScene === 'combat' ? ' selected' : ''}>120s Combat</option>
              <option value="dense_world"${st.guidedScene === 'dense_world' ? ' selected' : ''}>120s Dense City</option>
            </select>
            <select class="select-native" id="val-bench-res" title="Benchmark output resolution">
              <option value=""${st.benchResolution === '' ? ' selected' : ''}>Res: Current Config</option>
              <option value="1280x720"${st.benchResolution === '1280x720' ? ' selected' : ''}>720p (1280×720)</option>
              <option value="1920x1080"${st.benchResolution === '1920x1080' ? ' selected' : ''}>1080p (1920×1080)</option>
              <option value="2560x1440"${st.benchResolution === '2560x1440' ? ' selected' : ''}>1440p (2560×1440)</option>
              <option value="2560x1600"${st.benchResolution === '2560x1600' ? ' selected' : ''}>1600p (2560×1600 Laptop Native)</option>
              <option value="3840x2160"${st.benchResolution === '3840x2160' ? ' selected' : ''}>4K (3840×2160)</option>
            </select>
            <select class="select-native" id="val-bench-rt" title="RT diagnostic toggle">
              <option value="hardware"${st.benchRt === 'hardware' ? ' selected' : ''}>RT: Hardware (Accuracy)</option>
              <option value="off"${st.benchRt === 'off' ? ' selected' : ''}>RT: Off (Diagnostic)</option>
            </select>
            <select class="select-native" id="val-bench-rec" title="Reconstruction comparison">
              <option value=""${st.benchReconstruction === '' ? ' selected' : ''}>Recon: Current Config</option>
              <option value="native"${st.benchReconstruction === 'native' ? ' selected' : ''}>Native 1/1 (No DLSS, FG Off)</option>
              <option value="title_taau"${st.benchReconstruction === 'title_taau' ? ' selected' : ''}>Original Title TAAU (FG Off)</option>
              <option value="dlss_quality"${st.benchReconstruction === 'dlss_quality' ? ' selected' : ''}>DLSS Quality (FG Off)</option>
              <option value="dlss_balanced"${st.benchReconstruction === 'dlss_balanced' ? ' selected' : ''}>DLSS Balanced (FG Off)</option>
              <option value="dlss_performance"${st.benchReconstruction === 'dlss_performance' ? ' selected' : ''}>DLSS Performance (FG Off)</option>
            </select>
          </div>
        </div>

        <div class="setting-row">
          <div class="val-checks-row">
            <select class="select-native" id="val-mode-select">
              <option value="live"${st.mode === 'live' ? ' selected' : ''}>Mode: Live Gameplay + Standalone Suite</option>
              <option value="standalone"${st.mode === 'standalone' ? ' selected' : ''}>Mode: Standalone Synthetic GPU Only</option>
              <option value="reference"${st.mode === 'reference' ? ' selected' : ''}>Mode: Xbox Reference Comparison</option>
            </select>
            <label class="val-check-pill"><input type="checkbox" id="val-opt-elevate"${st.elevatePresentmon ? ' checked' : ''}> Elevate PresentMon ETW (UAC)</label>
            <label class="val-check-pill"><input type="checkbox" id="val-opt-debug"${st.debugLayer ? ' checked' : ''}> D3D12 Debug Layer + GBV</label>
            <label class="val-check-pill"><input type="checkbox" id="val-opt-bench"${st.benchPipelines ? ' checked' : ''}> Pipeline Cold/Warm Bench</label>
            <label class="val-check-pill"><input type="checkbox" id="val-opt-matrix"${st.includeMatrix ? ' checked' : ''}> Controlled Matrix Plan</label>
          </div>
        </div>

        <details class="val-disclosure">
          <summary>Manual Import / Override Files (Optional — automatic discovery is used by default)</summary>
          <div class="setting-row">
            <div class="setting-info">
              <span class="setting-label">Manual Trace &amp; CSV Overrides</span>
              <p class="setting-desc">CSV: ${esc(st.presentmonCsv || '(auto)')} · JSONL: ${esc(st.validatorLogPath || '(auto)')} · Log: ${esc(st.logPath || '(auto)')}</p>
            </div>
            <div class="setting-control-cell">
              <button type="button" class="btn sm" data-val-action="pick-presentmon">${icons.folder}<span>PresentMon CSV</span></button>
              <button type="button" class="btn sm" data-val-action="pick-jsonl">${icons.folder}<span>Validator JSONL</span></button>
              <button type="button" class="btn sm" data-val-action="pick-log">${icons.folder}<span>Runtime Log</span></button>
            </div>
          </div>
        </details>
      </section>

      ${r ? `
      ${perf?.worldLowFpsDiagnosis ? `<div class="val-diagnosis"><b>World Performance Diagnosis:</b> ${esc(perf.worldLowFpsDiagnosis)}</div>` : ''}
      <div class="val-kpi-grid">
        <div class="val-kpi">
          <span class="val-kpi-label">World Rendered FPS (Excl. Menus)</span>
          <span class="val-kpi-val">${fmtOpt(perf?.renderedFps, ' FPS', 1)}</span>
          <span class="val-kpi-sub">Presented: ${fmtOpt(perf?.presentedFps, ' FPS', 1)} · Displayed: ${fmtOpt(perf?.displayedFps, ' FPS', 1)} · FG: ${fmtOpt(perf?.generatedFps, ' FPS', 1)}</span>
        </div>
        <div class="val-kpi">
          <span class="val-kpi-label">Host GPU &amp; Driver</span>
          <span class="val-kpi-val">${esc(r.host?.adapter || 'Unknown')}</span>
          <span class="val-kpi-sub">Driver ${esc(r.host?.driverVersion || '?')} · ${esc(r.host?.dxrLabel || '')}</span>
        </div>
        <div class="val-kpi">
          <span class="val-kpi-label">Graphics &amp; Ray Tracing</span>
          <span class="val-kpi-val">${g?.passed ?? 0} Pass / ${g?.failed ?? 0} Fail</span>
          <span class="val-kpi-sub">DXR test: ${rt?.rtActive ? 'Active' : 'Off'} / ${rt?.rtOutputValidated ? 'Validated' : 'Unverified'} · Live RT: ${badge(rt?.liveRuntimeRtStatus || 'unverified')}</span>
        </div>
        <div class="val-kpi">
          <span class="val-kpi-label">DXGI VRAM &amp; Target</span>
          <span class="val-kpi-val">${fmtOpt(mem?.dedicatedUsedMb, ' MiB', 0)} / ${fmtOpt(mem?.dxgiBudgetMb, ' MiB', 0)}</span>
          <div class="val-bar-track"><div class="val-bar-fill" style="width:${vramPct.toFixed(1)}%"></div></div>
        </div>
      </div>

      ${(r.untestedAreas?.length ?? 0) > 0 ? `
      <section class="card">
        <div class="setting-row"><div class="setting-info">
          <span class="card-title">Unverified Scope (Honest Coverage Report)</span>
          <ul style="margin:8px 0 0 18px;color:var(--fg-muted);font-size:12.5px">
            ${r.untestedAreas.map((u: string) => `<li>${esc(u)}</li>`).join('')}
          </ul>
        </div></div>
      </section>` : ''}
      ` : `<div class="empty-state">Click <b>Start Auto Capture</b> during gameplay or <b>Run Validator</b> above to analyze GPU passes, bottlenecks, and frame pacing.</div>`}
    </div>`
}

function renderReference(): string {
  const list = st.profiles ?? []
  if (!list.length) return `<div class="empty-state">Reference profiles unavailable — ensure luffy-validator.exe is built.</div>`
  const keys = list[0]?.fields ?? []
  return `
    <div class="val-shell">
      <div class="val-toolbar">
        <span class="card-title">Xbox Console Reference vs Luffy Runtime Settings (Strict Provenance)</span>
        <div class="val-toolbar-group">
          <button type="button" class="btn sm" data-val-action="tpl-console-s">${icons.download}<span>Export Series S Template</span></button>
          <button type="button" class="btn sm" data-val-action="tpl-console-x">${icons.download}<span>Export Series X Template</span></button>
          <button type="button" class="btn sm primary" data-val-action="pick-ref-profile">${icons.upload}<span>Import Console Reference JSON</span></button>
        </div>
      </div>
      <section class="card" style="overflow-x:auto">
        <table class="val-table">
          <thead>
            <tr>
              <th>Setting</th>
              ${list.map((p: any) => `<th>${esc(p.name)}</th>`).join('')}
            </tr>
          </thead>
          <tbody>
            ${keys.map((f: any, idx: number) => `
              <tr>
                <td><b>${esc(f.label)}</b></td>
                ${list.map((p: any) => {
                  const cell = p.fields?.[idx]
                  return `<td>${esc(cell?.value ?? 'unknown')} ${badge(cell?.provenance ?? 'unknown')}<div class="val-kpi-sub">${esc(cell?.source ?? '')}</div></td>`
                }).join('')}
              </tr>
            `).join('')}
          </tbody>
        </table>
      </section>
    </div>`
}

function renderGraphics(): string {
  const tests = st.report?.graphics?.tests ?? []
  if (!tests.length) return `<div class="empty-state">Run validation to inspect Luffy Core translation, RDNA2 detiling &amp; D3D12 hardware checks.</div>`
  return `
    <section class="card" style="overflow-x:auto">
      <table class="val-table">
        <thead><tr><th>Tier</th><th>Category</th><th>Test</th><th>Status</th><th>Expected</th><th>Measured</th><th>Time</th></tr></thead>
        <tbody>
          ${tests.map((t: any) => `
            <tr>
              <td>${esc(t.tier)}</td>
              <td>${esc(t.category)}</td>
              <td><b>${esc(t.name)}</b><div class="val-kpi-sub">${esc(t.detail)}</div></td>
              <td>${badge(t.status)}</td>
              <td>${esc(t.expected)}</td>
              <td>${esc(t.measured)}</td>
              <td>${Number(t.durationMs || 0).toFixed(2)} ms</td>
            </tr>`).join('')}
        </tbody>
      </table>
    </section>`
}

function renderRayTracing(): string {
  const rt = st.report?.rayTracing
  if (!rt) return `<div class="empty-state">Run validation to verify DXR Tier, BLAS/TLAS construction, RayQuery outputs and live GPU RT passes.</div>`
  return `
    <div class="val-shell">
      <div class="val-kpi-grid">
        <div class="val-kpi"><span class="val-kpi-label">RT Requested</span><span class="val-kpi-val">${rt.rtRequested ? badge('pass') : badge('fail')}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">RT Supported</span><span class="val-kpi-val">${rt.rtSupported ? badge('pass') : badge('fail')}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Synthetic DXR execution</span><span class="val-kpi-val">${rt.rtActive ? badge('pass') : badge('fail')}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Synthetic DXR output</span><span class="val-kpi-val">${rt.rtOutputValidated ? badge('pass') : badge('fail')}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Live Title RT Passes</span><span class="val-kpi-val">${badge(rt.liveRuntimeRtStatus)}</span><span class="val-kpi-sub">${esc(rt.liveRuntimeDetail)}</span></div>
      </div>

      <section class="card">
        <table class="val-table">
          <thead><tr><th>GPU RT Pass</th><th>Status</th><th>Duration (ID3D12QueryHeap)</th><th>Detail</th></tr></thead>
          <tbody>
            ${(rt.passTimings ?? []).map((p: any) => `
              <tr><td><b>${esc(p.pass)}</b></td><td>${badge(p.status)}</td><td>${Number(p.durationMs).toFixed(4)} ms</td><td>${esc(p.detail)}</td></tr>
            `).join('')}
          </tbody>
        </table>
      </section>

      <section class="card">
        <table class="val-table">
          <thead><tr><th>DXR Verification</th><th>Status</th><th>Expected</th><th>Measured</th></tr></thead>
          <tbody>
            ${(rt.checks ?? []).map((c: any) => `
              <tr><td><b>${esc(c.name)}</b></td><td>${badge(c.status)}</td><td>${esc(c.expected)}</td><td>${esc(c.measured)}</td></tr>
            `).join('')}
          </tbody>
        </table>
      </section>
    </div>`
}

function renderPipelines(): string {
  const p = st.report?.pipelines
  if (!p) return `<div class="empty-state">Run validation to inspect discovered pipelines, stalls &amp; cold/warm benchmarks.</div>`
  return `
    <div class="val-shell">
      <div class="val-kpi-grid">
        <div class="val-kpi"><span class="val-kpi-label">Discovered Pipelines</span><span class="val-kpi-val">${p.totalDiscovered.toLocaleString()}</span><span class="val-kpi-sub">${p.cachePresent ? esc(p.cacheDir || '') : 'No cache dir scanned'}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Unique / Duplicates</span><span class="val-kpi-val">${p.uniqueKeys.toLocaleString()} / ${p.duplicateRequests.toLocaleString()}</span><span class="val-kpi-sub">Canonical dedup candidates: ${p.canonicalDedupCandidates.toLocaleString()}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Required vs Speculative</span><span class="val-kpi-val">${p.requiredDrawnOrCompute.toLocaleString()} / ${p.speculativeUnused.toLocaleString()}</span><span class="val-kpi-sub">Gfx:${p.graphicsPipelines} Mesh:${p.meshPipelines} CS:${p.computePipelines}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">First-Use Runtime Stalls</span><span class="val-kpi-val">${p.logFirstUseStalls}</span><span class="val-kpi-sub">Worst stall: ${fmtOpt(p.logWorstStallMs, ' ms')} · Blobs: ${p.cachedBlobsCount.toLocaleString()} (${p.cachedBlobsMb.toFixed(1)} MiB)</span></div>
      </div>

      <section class="card"><div class="setting-row"><div class="setting-info">
        <span class="card-title">Why 88,497 Pipelines Are Discovered &amp; Safe Deduplication Plan</span>
        <p class="setting-desc" style="margin-top:6px">${esc(p.rootCause88497)}</p>
        <ul style="margin:8px 0 0 18px;font-size:12.5px;color:var(--fg-muted)">
          ${(p.dedupRecommendations ?? []).map((d: string) => `<li>${esc(d)}</li>`).join('')}
        </ul>
      </div></div></section>

      ${(p.workerBench?.length ?? 0) > 0 ? `
      <section class="card">
        <div class="setting-row"><span class="card-title">Isolated Cold vs Warm ID3D12PipelineLibrary Benchmark (DXC: ${fmtOpt(p.dxcCompileMs, ' ms', 1)}, Blob: ${p.benchBlobKb ?? 0} KiB)</span></div>
        <table class="val-table">
          <thead><tr><th>Workers</th><th>Cold Compile</th><th>Cold Throughput</th><th>Warm Load</th><th>Warm Throughput</th><th>RAM Delta</th></tr></thead>
          <tbody>
            ${p.workerBench.map((w: any) => `
              <tr><td>${w.workers}T</td><td>${w.coldMs.toFixed(2)} ms</td><td>${w.coldPsosPerSec.toFixed(1)} PSO/s</td><td>${w.warmMs.toFixed(2)} ms</td><td>${w.warmPsosPerSec.toFixed(1)} PSO/s</td><td>${w.ramDeltaMb.toFixed(2)} MiB</td></tr>
            `).join('')}
          </tbody>
        </table>
      </section>` : ''}
    </div>`
}

function renderMemory(): string {
  const m = st.report?.memory
  if (!m) return `<div class="empty-state">Run validation to inspect live DXGI VRAM budget, commit, pressure events &amp; leaks.</div>`
  return `
    <div class="val-shell">
      <div class="val-kpi-grid">
        <div class="val-kpi"><span class="val-kpi-label">Physical VRAM / DXGI Budget</span><span class="val-kpi-val">${m.physicalVramMb.toFixed(0)} / ${m.dxgiBudgetMb.toFixed(0)} MiB</span><span class="val-kpi-sub">CardMem target: ${m.cardmemTargetMb.toFixed(0)} MiB</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Dedicated / Shared GPU Use</span><span class="val-kpi-val">${m.dedicatedUsedMb.toFixed(1)} / ${m.sharedUsedMb.toFixed(1)} MiB</span><span class="val-kpi-sub">8 GB Stress: ${badge(m.stressStatus)} (Δ ${m.stressFragDeltaMb.toFixed(1)} MiB)</span></div>
        <div class="val-kpi"><span class="val-kpi-label">System RAM (Total / Free)</span><span class="val-kpi-val">${m.sysTotalRamMb.toFixed(0)} / ${m.sysAvailRamMb.toFixed(0)} MiB</span><span class="val-kpi-sub">WorkingSet: ${m.processWorkingSetMb.toFixed(1)} MiB · Commit: ${m.processPrivateCommitMb.toFixed(1)} MiB</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Accuracy Quality Guard</span><span class="val-kpi-val">${m.qualityReductionDetected ? badge('fail') : badge('pass')}</span><span class="val-kpi-sub">${esc(m.qualityReductionDetail)}</span></div>
      </div>
      <section class="card"><div class="setting-row"><div class="setting-info">
        <span class="card-title">8 GB Residency &amp; Leak Check</span>
        <p class="setting-desc">${esc(m.detail)} | Pressure events: ${m.livePressureEvents} | Max pressure: ${m.liveMaxPressureLevel} | Leak suspected: ${String(m.leakSuspected)}</p>
      </div></div></section>
    </div>`
}

function renderPerformance(): string {
  const p = st.report?.performance
  if (!p) return `<div class="empty-state">Use <b>Start Auto Capture</b> during gameplay or <b>Run Validator</b> to analyze frame pacing and bottlenecks.</div>`
  const pmv = p.presentmonValidation
  const cats = p.categories ?? []
  const bns = p.rankedBottlenecks ?? []
  const passes = p.gpuPasses ?? []

  return `
    <div class="val-shell">
      <div class="val-diagnosis">
        <b>World Low-FPS Primary Diagnosis:</b> ${esc(p.worldLowFpsDiagnosis)}
        <div class="val-kpi-sub" style="margin-top:4px">
          Source: <code>${esc(p.sourceKind)}</code> · True Per-Frame Percentiles: <b>${p.isPerFrame ? 'YES (PresentMon / frame_sample)' : 'NO (Withheld — never calculated from 1s windows)'}</b>
        </div>
      </div>

      <div class="val-kpi-grid">
        <div class="val-kpi"><span class="val-kpi-label">Rendered FPS (Excl. FG)</span><span class="val-kpi-val">${fmtOpt(p.renderedFps, ' FPS', 1)}</span><span class="val-kpi-sub">True engine render rate · Samples: ${p.sampleCount}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Presented / Displayed FPS</span><span class="val-kpi-val">${fmtOpt(p.presentedFps, ' FPS', 1)}</span><span class="val-kpi-sub">Displayed: ${fmtOpt(p.displayedFps, ' FPS', 1)}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Generated FPS (DLSS/XeSS FG)</span><span class="val-kpi-val">${fmtOpt(p.generatedFps, ' FPS', 1)}</span><span class="val-kpi-sub">Baseline requires FG = 0.0</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Frame Time / P95 / P99 / 1% Low</span><span class="val-kpi-val">${fmtOpt(p.avgFrameMs, ' ms')}</span><span class="val-kpi-sub">P95: ${fmtOpt(p.p95FrameMs, ' ms')} · P99: ${fmtOpt(p.p99FrameMs, ' ms')} · 1% Low: ${fmtOpt(p.low1PctFps, ' FPS', 1)}</span></div>
      </div>

      ${bns.length ? `
      <section class="card" style="overflow-x:auto">
        <div class="setting-row"><span class="card-title">Ranked Bottlenecks (Ordered by Measured ms/frame vs 33.33 ms Budget)</span></div>
        <table class="val-table">
          <thead><tr><th>Rank</th><th>Bottleneck Category</th><th>Measured</th><th>% of 33.33ms</th><th>Evidence</th></tr></thead>
          <tbody>
            ${bns.map((b: any) => `
              <tr><td><b>#${b.rank}</b></td><td><b>${esc(b.category)}</b><div class="val-kpi-sub">${esc(b.explanation)}</div></td><td><b>${b.measuredMs.toFixed(2)} ms</b></td><td>${b.pctOf33msBudget.toFixed(1)}%</td><td>${esc(b.evidence)}</td></tr>
            `).join('')}
          </tbody>
        </table>
      </section>` : ''}

      ${cats.length ? `
      <section class="card" style="overflow-x:auto">
        <div class="setting-row"><span class="card-title">Gameplay vs Non-Gameplay Breakdown (Menus &amp; Loading Excluded From World FPS)</span></div>
        <table class="val-table">
          <thead><tr><th>Category</th><th>World FPS?</th><th>Samples</th><th>Rendered</th><th>Presented</th><th>Displayed</th><th>Generated</th><th>Avg ms</th><th>P95 ms</th><th>1% Low</th></tr></thead>
          <tbody>
            ${cats.map((c: any) => `
              <tr>
                <td><b>${esc(c.category)}</b></td>
                <td>${c.excludeFromWorld ? badge('unknown') : badge('pass')}</td>
                <td>${c.sampleCount}</td>
                <td>${fmtOpt(c.renderedFps, '', 1)}</td>
                <td>${fmtOpt(c.presentedFps, '', 1)}</td>
                <td>${fmtOpt(c.displayedFps, '', 1)}</td>
                <td>${fmtOpt(c.generatedFps, '', 1)}</td>
                <td>${fmtOpt(c.avgFrameMs, ' ms')}</td>
                <td>${fmtOpt(c.p95FrameMs, ' ms')}</td>
                <td>${fmtOpt(c.low1PctFps, ' FPS', 1)}</td>
              </tr>
            `).join('')}
          </tbody>
        </table>
      </section>` : ''}

      ${passes.length ? `
      <section class="card" style="overflow-x:auto">
        <div class="setting-row"><span class="card-title">Per-Pass GPU Timestamps (cardzones ID3D12QueryHeap)</span></div>
        <table class="val-table">
          <thead><tr><th>Pass / Shader Group</th><th>Queue</th><th>RT?</th><th>Avg ms/frame</th><th>Stretches/f</th><th>Longest</th></tr></thead>
          <tbody>
            ${passes.map((g: any) => `
              <tr><td><b>${esc(g.name)}</b></td><td>${esc(g.queue)}</td><td>${g.isRt ? badge('pass') : ''}</td><td>${g.avgMs.toFixed(3)} ms</td><td>${g.stretchesPerFrame.toFixed(1)}</td><td>${g.longestMs.toFixed(3)} ms</td></tr>
            `).join('')}
          </tbody>
        </table>
      </section>` : ''}

      ${pmv ? `
      <section class="card">
        <div class="setting-row"><div class="setting-info">
          <span class="card-title">PresentMon CSV Schema &amp; Primary SwapChain Validation</span>
          <p class="setting-desc">Schema: <b>${esc(pmv.schemaVersion)}</b> · Selected Process: <b>${esc(pmv.selectedProcess || '?')}</b> (PID ${pmv.selectedPid ?? '?'}) · Primary SwapChain: <code>${esc(pmv.selectedSwapchain || '?')}</code> · Dropped: ${pmv.droppedFrames} · Excluded FG Frames: ${pmv.generatedFramesExcluded}</p>
          ${pmv.warnings?.length ? `<p class="setting-desc">${esc(pmv.warnings.join(' | '))}</p>` : ''}
        </div></div>
      </section>` : ''}

      <section class="card">
        <div class="setting-row"><span class="card-title">Capture &amp; Profiler Tools (Synthetic Queue Sanity: ${p.syntheticQueueFrames}f = ${p.syntheticAvgSubmitMs.toFixed(3)} ms — Never Used As FPS)</span></div>
        <table class="val-table">
          <thead><tr><th>Tool</th><th>Status</th><th>Detected Path / Launch Command</th></tr></thead>
          <tbody>
            ${(p.tools ?? []).map((t: any) => `
              <tr>
                <td><b>${esc(t.name)}</b></td>
                <td>${t.available ? badge('pass') : badge('unknown')}</td>
                <td><code>${esc(t.path || t.commandHint)}</code></td>
              </tr>
            `).join('')}
          </tbody>
        </table>
      </section>
    </div>`
}

function renderImages(): string {
  const ir = st.imageResult ?? st.report?.imageComparison
  return `
    <div class="val-shell">
      <section class="card">
        <div class="setting-row">
          <div class="setting-info">
            <span class="setting-label">Xbox Reference Screenshot &amp; Metadata Guard</span>
            <p class="setting-desc"><bdi dir="ltr">${esc(st.refImage || 'Not selected')}</bdi></p>
          </div>
          <div class="setting-control-cell">
            <button type="button" class="btn sm" data-val-action="tpl-image-meta">${icons.download}<span>Export .meta.json Template</span></button>
            <button type="button" class="btn sm" data-val-action="pick-ref-img">${icons.folder}<span>Choose Reference</span></button>
          </div>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <span class="setting-label">Luffy Capture Screenshot</span>
            <p class="setting-desc"><bdi dir="ltr">${esc(st.capImage || 'Not selected')}</bdi></p>
          </div>
          <div class="setting-control-cell">
            <button type="button" class="btn sm" data-val-action="pick-cap-img">${icons.folder}<span>Choose Capture</span></button>
            <button type="button" class="btn sm primary" data-val-action="run-image-compare"${!st.refImage || !st.capImage ? ' disabled' : ''}>Run Comparison</button>
          </div>
        </div>
      </section>

      ${ir ? `
        ${ir.conditionMismatch ? `
        <section class="card"><div class="setting-row"><div class="setting-info">
          ${badge('fail')} <b>Capture Condition Mismatch — Fidelity Score Withheld</b>
          <p class="setting-desc">${esc((ir.mismatchReasons ?? []).join('; '))}</p>
        </div></div></section>` : `
        <div class="val-kpi-grid">
          <div class="val-kpi"><span class="val-kpi-label">PSNR / Mean Diff</span><span class="val-kpi-val">${fmtOpt(ir.psnrDb, ' dB')}</span><span class="val-kpi-sub">Mean Δ=${fmtOpt(ir.meanPixelDiff, ' /255')}</span></div>
          <div class="val-kpi"><span class="val-kpi-label">SSIM / MS-SSIM</span><span class="val-kpi-val">${fmtOpt(ir.ssim, '', 4)} / ${fmtOpt(ir.msSsim, '', 4)}</span><span class="val-kpi-sub">Hist=${fmtOpt(ir.histogramSimilarity, '', 4)} Edge=${fmtOpt(ir.edgeSimilarity, '', 4)}</span></div>
          <div class="val-kpi"><span class="val-kpi-label">Defect Scanners</span><span class="val-kpi-val">${ir.captureBlackFrame ? badge('fail') : badge('pass')}</span><span class="val-kpi-sub">Striping=${Number(ir.captureVerticalStriping).toFixed(4)} Banding=${Number(ir.captureHorizontalBanding).toFixed(4)}</span></div>
        </div>`}

        ${(st.refPreviewUrl && st.capPreviewUrl) ? `
        <section class="card"><div class="setting-row"><div class="setting-info" style="width:100%">
          <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px">
            <span class="card-title">Interactive Adjustable Overlay</span>
            <label style="font-size:12px">Capture Opacity: <b id="val-overlay-readout">${st.overlayOpacity}%</b>
              <input type="range" id="val-overlay-slider" min="0" max="100" value="${st.overlayOpacity}">
            </label>
          </div>
          <div class="val-overlay-stage">
            <img src="${st.refPreviewUrl}" alt="Reference">
            <img src="${st.capPreviewUrl}" id="val-overlay-cap" class="val-overlay-top" style="opacity:${st.overlayOpacity / 100}" alt="Capture Overlay">
          </div>
        </div></div></section>` : ''}

        <div class="val-img-grid">
          ${st.refPreviewUrl ? `<div class="val-img-box"><span class="card-title">Xbox Reference (${ir.refWidth}×${ir.refHeight})</span><img src="${st.refPreviewUrl}" alt="Reference"></div>` : ''}
          ${st.capPreviewUrl ? `<div class="val-img-box"><span class="card-title">Luffy Capture (${ir.capWidth}×${ir.capHeight})</span><img src="${st.capPreviewUrl}" alt="Capture"></div>` : ''}
          ${st.heatmapPreviewUrl ? `<div class="val-img-box"><span class="card-title">Difference Heatmap</span><img src="${st.heatmapPreviewUrl}" alt="Heatmap"></div>` : ''}
        </div>
      ` : ''}
    </div>`
}

function renderBuildCompare(): string {
  const d = st.buildDiff
  return `
    <div class="val-shell">
      <section class="card">
        <div class="setting-row">
          <div class="setting-info">
            <span class="setting-label">Baseline Build Report (.json)</span>
            <p class="setting-desc"><bdi dir="ltr">${esc(st.baselineJson || 'Not selected')}</bdi></p>
          </div>
          <button type="button" class="btn sm" data-val-action="pick-base-json">${icons.folder}<span>Choose Baseline</span></button>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <span class="setting-label">Candidate Build Report (.json)</span>
            <p class="setting-desc"><bdi dir="ltr">${esc(st.candidateJson || 'Not selected')}</bdi></p>
          </div>
          <div class="setting-control-cell">
            <button type="button" class="btn sm" data-val-action="pick-cand-json">${icons.folder}<span>Choose Candidate</span></button>
            <button type="button" class="btn sm primary" data-val-action="run-build-compare"${!st.baselineJson || !st.candidateJson ? ' disabled' : ''}>Compare Builds</button>
          </div>
        </div>
      </section>

      ${d ? `
        <div class="val-kpi-grid">
          <div class="val-kpi"><span class="val-kpi-label">Overall Verdict</span><span class="val-kpi-val">${badge(d.overallVerdict)}</span><span class="val-kpi-sub">${d.regressions} regressions · ${d.improvements} improvements</span></div>
          <div class="val-kpi"><span class="val-kpi-label">Commits</span><span class="val-kpi-val">${esc(d.baselineCommit)} → ${esc(d.candidateCommit)}</span><span class="val-kpi-sub">Drivers: ${esc(d.baselineDriver)} → ${esc(d.candidateDriver)}</span></div>
        </div>
        <section class="card" style="overflow-x:auto">
          <table class="val-table">
            <thead><tr><th>Category</th><th>Metric</th><th>Baseline</th><th>Candidate</th><th>Delta</th><th>Verdict</th></tr></thead>
            <tbody>
              ${(d.deltas ?? []).map((x: any) => `
                <tr><td>${esc(x.category)}</td><td><b>${esc(x.metric)}</b></td><td>${esc(x.baseline)}</td><td>${esc(x.candidate)}</td><td>${esc(x.delta)}</td><td>${badge(x.verdict)}</td></tr>
              `).join('')}
            </tbody>
          </table>
        </section>` : ''}
    </div>`
}

function renderInspector(cfg: Config): string {
  const status = st.inspStatus
  const live = status?.liveStatus
  const s = live?.sample
  const gpu = live?.gpu
  const hotkeys = live?.hotkeys
  const passes = live?.gpu_passes
  const anomalies: any[] = live?.recent_anomalies ?? []
  const events: any[] = status?.events ?? []
  const bundles: any[] = status?.bundles ?? []
  const b = st.inspBundle
  const isLive = Boolean(s && live?.ts_ms && Date.now() - live.ts_ms < 8000)

  return `
    <div class="val-shell">
      <section class="card">
        <div class="setting-row">
          <div class="setting-info">
            <span class="setting-label">Luffy Inspector — Live Playtesting &amp; Anomaly Companion</span>
            <p class="setting-desc">
              Status: ${isLive ? `<span class="val-badge pass">Live PID ${live.pid}</span>` : st.inspArmed ? `<span class="val-badge luffy_runtime_setting">Armed for Next Play</span>` : `<span class="val-badge">Idle (Zero Overhead)</span>`} ·
              GPU: <b>${esc(gpu?.name || 'NVIDIA RTX (starts on instrumented launch)')}</b>${gpu?.driver ? ` (${esc(gpu.driver)})` : ''} ·
              Dir: <code>${esc(status?.inspectorDir || (cfg.paths.dataDir ? `${cfg.paths.dataDir}\\inspector` : 'auto'))}</code>
            </p>
            <p class="setting-desc">
              Active Hotkeys:
              Bug <b>${esc(hotkeys?.bug_capture || 'Ctrl+Shift+F8')}</b> ·
              Rec <b>${esc(hotkeys?.toggle_recording || 'Ctrl+Shift+F9')}</b> ·
              Scene <b>${esc(hotkeys?.mark_scene || 'Ctrl+Shift+F10')}</b> ·
              Bundle <b>${esc(hotkeys?.export_bundle || 'Ctrl+Shift+F11')}</b>
              <span style="opacity:0.75">(Modifiers avoid collisions with bare F8–F10 runtime bindings)</span>
            </p>
          </div>
          <div class="setting-control-cell" style="flex-wrap:wrap;gap:6px">
            <button type="button" class="btn sm ${st.inspArmed ? '' : 'primary'}" data-val-action="insp-arm">
              ${icons.shieldCheck}<span>${st.inspArmed ? 'Disarm Play Instrumentation' : 'Arm Inspector for Play'}</span>
            </button>
            <button type="button" class="btn sm" data-val-action="insp-refresh">${icons.refresh}<span>Refresh</span></button>
          </div>
        </div>

        <div class="setting-row">
          <div class="val-checks-row">
            <label class="val-check-pill"><input type="checkbox" id="insp-opt-anomalies"${st.inspAnomalies ? ' checked' : ''}> Anomaly Probe (White/Black/NaN/Banding)</label>
            <label class="val-check-pill"><input type="checkbox" id="insp-opt-autocap"${st.inspAutoCapture ? ' checked' : ''}> Auto-Capture Bug on Anomaly</label>
            <label class="val-check-pill"><input type="checkbox" id="insp-opt-passes"${st.inspGpuPasses ? ' checked' : ''}> GPU Pass Timers</label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <span class="setting-label">Hotkeys &amp; Live Runtime Controls</span>
            <p class="setting-desc">Preset spec (comma-separated, e.g. <code>bug=Ctrl+Shift+F8</code> or <code>bare</code>).</p>
          </div>
          <div class="setting-control-cell" style="flex-wrap:wrap;gap:6px">
            <input type="text" id="insp-hotkeys-input" class="input" style="min-width:340px" value="${esc(st.inspHotkeys)}" />
            <button type="button" class="btn sm" data-val-action="insp-apply-hotkeys">Apply Hotkeys</button>
            <input type="text" id="insp-scene-label" class="input" placeholder="Scene label (e.g. beach_drive)" value="${esc(st.inspSceneLabel)}" />
            <button type="button" class="btn sm" data-val-action="insp-mark-scene">Mark Scene (F10)</button>
            <button type="button" class="btn sm primary" data-val-action="insp-capture-bug">Capture Bug (F8)</button>
            <button type="button" class="btn sm" data-val-action="insp-toggle-rec">${live?.recording_active === false ? 'Resume Rec (F9)' : 'Pause Rec (F9)'}</button>
            <button type="button" class="btn sm" data-val-action="insp-export-bundle">Export Bundle (F11)</button>
          </div>
        </div>
      </section>

      ${s ? `
        <div class="val-kpi-grid">
          <div class="val-kpi">
            <span class="val-kpi-label">Rendered / Displayed FPS</span>
            <span class="val-kpi-val">${Number(s.rendered_fps).toFixed(1)} / ${Number(s.displayed_fps).toFixed(1)} FPS</span>
            <span class="val-kpi-sub">${Number(s.dt_ms).toFixed(2)} ms · FG: ${esc(s.fg_backend)} (×${s.fg_multiplier})</span>
          </div>
          <div class="val-kpi">
            <span class="val-kpi-label">CPU Submit &amp; Sync Waits</span>
            <span class="val-kpi-val">CPU ${Number(s.cpu_submit_ms).toFixed(2)} ms</span>
            <span class="val-kpi-sub">GPU Wait ${Number(s.gpu_wait_ms).toFixed(2)} · Thin ${Number(s.thin_wait_ms).toFixed(2)} · PSO ${Number(s.pso_wait_ms).toFixed(2)} · Reflex ${Number(s.reflex_ms).toFixed(2)} ms</span>
          </div>
          <div class="val-kpi">
            <span class="val-kpi-label">VRAM &amp; Residency</span>
            <span class="val-kpi-val">${Number(s.vram_used_mb).toFixed(0)} / ${Number(s.vram_budget_mb).toFixed(0)} MiB</span>
            <span class="val-kpi-sub">Copies: ${Number(s.copies_pool_mb).toFixed(0)} · Streamed: ${Number(s.streamed_pool_mb).toFixed(0)} · RAM WS: ${Number(s.ram_working_set_mb).toFixed(0)} MiB · Pressure L${s.pressure_level}</span>
          </div>
          <div class="val-kpi">
            <span class="val-kpi-label">Resolution, RT &amp; Pipelines</span>
            <span class="val-kpi-val">${s.internal_res?.[0]}×${s.internal_res?.[1]} → ${s.output_res?.[0]}×${s.output_res?.[1]}</span>
            <span class="val-kpi-sub">${esc(s.upscaler)} · RT: ${s.rt_active ? 'Active' : 'Inactive'} · PSOs: ${Number(s.made_pso) + Number(s.loaded_pso)} (${s.making_pso} compiling)</span>
          </div>
        </div>
        ${live?.pipeline_summary || live?.startup ? `
        <div class="val-kpi-grid">
          <div class="val-kpi">
            <span class="val-kpi-label">Startup Timing Phases</span>
            <span class="val-kpi-val">World ${live?.startup?.playable_world_ms ?? '-'} ms</span>
            <span class="val-kpi-sub">Launcher UI ${st.launcherReadyMs} ms · Init ${live?.startup?.runtime_init_ms ?? '-'} ms · 1st Frame ${live?.startup?.first_frame_ms ?? '-'} ms</span>
          </div>
          <div class="val-kpi">
            <span class="val-kpi-label">Discovered &amp; Deduplicated PSOs</span>
            <span class="val-kpi-val">${live?.pipeline_summary?.unique_pipelines ?? 0} unique / ${live?.pipeline_summary?.created_total ?? 0}</span>
            <span class="val-kpi-sub">Deduped ${live?.pipeline_summary?.deduplicated ?? 0} · Req ${live?.pipeline_summary?.required_queued ?? 0} vs Spec ${live?.pipeline_summary?.speculative_queued ?? 0}</span>
          </div>
          <div class="val-kpi">
            <span class="val-kpi-label">Cache Hit &amp; Invalidation</span>
            <span class="val-kpi-val">${Number(live?.pipeline_summary?.cache_hit_rate_pct ?? 0).toFixed(1)}% hit</span>
            <span class="val-kpi-sub">Loaded ${live?.pipeline_summary?.cache_loaded ?? 0} + Skip ${live?.pipeline_summary?.manifest_skipped ?? 0} vs Made ${live?.pipeline_summary?.cache_made ?? 0} (${esc(live?.pipeline_summary?.manifest_reason || 'n/a')})</span>
          </div>
          <div class="val-kpi">
            <span class="val-kpi-label">Worker Util &amp; Stalls</span>
            <span class="val-kpi-val">${Number(live?.pipeline_summary?.worker_utilization_pct ?? 0).toFixed(1)}% util (${live?.pipeline_summary?.workers_busy ?? 0}/${live?.pipeline_summary?.workers_total ?? 0})</span>
            <span class="val-kpi-sub">First-use stalls: ${live?.pipeline_summary?.first_use_stalls ?? 0} · Refused ${live?.pipeline_summary?.cache_refused ?? 0} · Damaged ${live?.pipeline_summary?.cache_damaged ?? 0}</span>
          </div>
        </div>` : ''}
      ` : `<div class="empty-state">Launcher Ready in <b>${st.launcherReadyMs} ms</b>. No live Inspector telemetry yet — click "Arm Inspector for Play" then launch Play.</div>`}

      <div class="val-kpi-grid">
        <section class="card">
          <div class="card-title">Recent Anomalies (${anomalies.length})</div>
          ${anomalies.length ? `
            <table class="val-table">
              <thead><tr><th>Frame</th><th>Anomaly</th><th>Severity</th><th>Detail</th></tr></thead>
              <tbody>
                ${anomalies.map(a => `<tr><td>${a.frame}</td><td><b>${esc(a.kind)}</b></td><td>${badge(a.severity)}</td><td>${esc(a.detail)}</td></tr>`).join('')}
              </tbody>
            </table>
          ` : '<div class="empty-state">No anomalies flagged in rolling buffer.</div>'}
        </section>

        <section class="card">
          <div class="card-title">Top GPU Passes ${passes ? `(Gfx ${Number(passes.gfx_ms).toFixed(2)} ms · RT ${Number(passes.rt_ms).toFixed(2)} ms)` : ''}</div>
          ${passes?.passes?.length ? `
            <table class="val-table">
              <thead><tr><th>Pass</th><th>Queue</th><th>Avg ms</th><th>RT</th></tr></thead>
              <tbody>
                ${passes.passes.slice(0, 10).map((p: any) => `<tr><td>${esc(p.name)}</td><td>${esc(p.queue)}</td><td>${Number(p.avg_ms).toFixed(3)}</td><td>${p.is_rt ? 'Yes' : '-'}</td></tr>`).join('')}
              </tbody>
            </table>
          ` : '<div class="empty-state">Enable GPU Pass Timers or Start Capture to display per-pass timings.</div>'}
        </section>
      </div>

      <section class="card">
        <div class="card-title">Captured Bug &amp; Diagnostic Bundles (${bundles.length})</div>
        ${bundles.length ? bundles.map(item => `
          <div class="runtime-row">
            <div class="runtime-info">
              <div class="runtime-title-line">
                <span class="dot ${item.kind === 'bug' ? 'warn' : 'ok'}"></span>
                <span class="runtime-title">${esc(item.name)}</span>
                <span class="runtime-tag">${esc(item.kind.toUpperCase())}</span>
                ${item.hasScreenshot ? '<span class="val-badge pass">PNG</span>' : ''}
              </div>
              <p class="runtime-detail">${esc(item.metadata?.reason || '')} · Frame ${esc(String(item.metadata?.frame ?? '-'))} · <bdi dir="ltr">${esc(item.path)}</bdi></p>
            </div>
            <div class="runtime-actions">
              <button type="button" class="btn sm" data-insp-bundle="${esc(item.path)}">Inspect Bundle</button>
            </div>
          </div>
        `).join('') : '<div class="empty-state">No Inspector bundles saved yet. Press Ctrl+Shift+F8 (or click Capture Bug) during gameplay.</div>'}
      </section>

      ${b ? `
        <section class="card">
          <div class="card-title">Bundle Preview — <bdi dir="ltr">${esc(b.bundleDir)}</bdi></div>
          <p class="setting-desc">
            Telemetry Samples (30s): <b>${b.telemetryCount ?? 0}</b> ·
            Sanitized Inputs: <b>${Array.isArray(b.inputs) ? b.inputs.length : 0}</b> ·
            Scene: <b>${esc(b.metadata?.scene_marker || 'none')}</b>
          </p>
          ${b.screenshotDataUrl ? `<img src="${b.screenshotDataUrl}" alt="Captured Swapchain Screenshot" style="max-width:100%;max-height:340px;border-radius:var(--r);border:1px solid var(--border);margin:8px 0" />` : '<p class="setting-desc">No screenshot PNG found in this bundle yet (wait one frame after pressing hotkey).</p>'}
          ${b.logTail ? `<details class="val-disclosure" open><summary>Runtime Log Tail</summary><pre class="code-preview" style="max-height:220px;overflow:auto;font-size:11.5px">${esc(b.logTail)}</pre></details>` : ''}
        </section>
      ` : ''}

      ${events.length ? `
        <section class="card">
          <div class="card-title">AI-Readable Event Stream (Latest ${events.length} JSONL events)</div>
          <pre class="code-preview" style="max-height:200px;overflow:auto;font-size:11.5px">${esc(events.map(e => JSON.stringify(e)).join('\n'))}</pre>
        </section>
      ` : ''}
    </div>`
}

function renderReports(): string {
  return `
    <div class="val-shell">
      <div class="val-toolbar">
        <span class="card-title">Saved Validator Reports (${st.reports.length})</span>
        <div class="val-toolbar-group">
          <button type="button" class="btn sm primary" data-val-action="export-bundle">${icons.download}<span>Export Diagnostic Bundle (.zip)</span></button>
          <button type="button" class="btn sm" data-val-action="open-reports-folder">${icons.folder}<span>Open Reports Folder</span></button>
          <button type="button" class="btn sm" data-val-action="refresh-reports">${icons.refresh}<span>Refresh</span></button>
        </div>
      </div>
      <section class="card">
        ${st.reports.length ? st.reports.map(r => `
          <div class="runtime-row">
            <div class="runtime-info">
              <div class="runtime-title-line">
                <span class="dot ok"></span>
                <span class="runtime-title">${esc(r.name)}</span>
                <span class="runtime-tag">${esc(r.kind.toUpperCase())}</span>
              </div>
              <p class="runtime-detail">${(r.sizeBytes / 1024).toFixed(1)} KiB · <bdi dir="ltr">${esc(r.path)}</bdi></p>
            </div>
            <div class="runtime-actions">
              ${r.kind === 'json' && r.name.startsWith('luffy-val-') ? `<button type="button" class="btn sm" data-val-load="${esc(r.path)}">Load</button>` : ''}
              <button type="button" class="btn sm" data-val-export="${esc(r.path)}">${icons.download}<span>Export</span></button>
            </div>
          </div>`).join('') : '<div class="empty-state">No reports generated yet.</div>'}
      </section>
    </div>`
}

export async function handleValidatorClick(
  button: HTMLButtonElement,
  cfg: Config,
  refreshUi: () => void,
  showNotice: (msg: unknown, err?: boolean) => void,
): Promise<boolean> {
  if (button.dataset.valPage) {
    st.page = button.dataset.valPage as ValidatorPage
    if (st.page === 'inspector') {
      void refreshInspector(cfg, refreshUi, true)
    }
    syncInspectorPolling(cfg, refreshUi)
    refreshUi()
    return true
  }
  if (button.dataset.inspBundle) {
    try {
      st.inspBundle = await invoke('validator_inspector_read_bundle', { bundleDir: button.dataset.inspBundle })
      refreshUi()
    } catch (e) { showNotice(e, true) }
    return true
  }
  if (button.dataset.valMark) {
    try {
      const m = button.dataset.valMark
      await invoke('validator_mark_scene', { scene: m })
      st.capturePhase = m
      refreshUi()
    } catch (e) { showNotice(e, true) }
    return true
  }
  if (button.dataset.valLoad) {
    try {
      const p = button.dataset.valLoad
      const text = await invoke<string>('validator_read_text', { path: p })
      st.report = JSON.parse(text)
      st.reportPath = p
      if (st.report?.profiles) st.profiles = st.report.profiles
      st.statusMsg = `Loaded ${p.split(/[\\/]/).pop()}`
      st.page = 'overview'
      refreshUi()
    } catch (e) { showNotice(e, true) }
    return true
  }
  if (button.dataset.valExport) {
    const src = button.dataset.valExport
    const dst = await save({ defaultPath: src.split(/[\\/]/).pop() || 'report.json' })
    if (typeof dst === 'string') {
      try {
        await invoke('validator_export_report', { source: src, destination: dst })
        showNotice(`Exported report to ${dst}`)
      } catch (e) { showNotice(e, true) }
    }
    return true
  }
  const act = button.dataset.valAction
  if (!act) return false

  try {
    switch (act) {
      case 'refresh-discover':
        await refreshDiscovery(cfg, refreshUi)
        break
      case 'install-presentmon': {
        showNotice('Downloading official PresentMon 2.6.1 (SHA-256 verified)…')
        const dst = await invoke<string>('validator_install_presentmon', { larpExe: cfg.paths.larpExe || '' })
        await refreshDiscovery(cfg, refreshUi)
        showNotice(`Installed PresentMon 2.6.1 to ${dst}`)
        break
      }
      case 'start-capture':
      case 'start-guided-120': {
        const guided = act === 'start-guided-120'
        await invoke('validator_start_capture', {
          request: {
            guidedBenchmark: guided,
            guidedScene: st.guidedScene,
            durationSecs: guided ? 120 : 0,
            elevatePresentmon: st.elevatePresentmon,
            targetPid: st.discovery?.activePid ?? null,
            benchResolution: st.benchResolution || null,
            benchRt: st.benchRt || null,
            benchReconstruction: st.benchReconstruction || null,
            config: cfg,
          },
        })
        st.capturing = true
        refreshUi()
        break
      }
      case 'stop-capture':
        await invoke('validator_stop_capture')
        st.capturing = false
        refreshUi()
        break
      case 'start':
        st.active = true
        st.statusMsg = 'Running Luffy Validator…'
        refreshUi()
        await invoke('validator_start', {
          larpExe: cfg.paths.larpExe || '',
          request: {
            mode: st.mode,
            debugLayer: st.debugLayer,
            benchPipelines: st.benchPipelines,
            includeMatrix: st.includeMatrix,
            cacheDir: cfg.paths.cacheDir || null,
            gameDir: cfg.paths.gameDir || null,
            runtimeExe: cfg.paths.larpExe || null,
            logPath: st.logPath || null,
            validatorLogPath: st.validatorLogPath || null,
            presentmonCsv: st.presentmonCsv || null,
            markersPath: st.markersPath || null,
            autoDiscover: true,
            referenceProfile: st.refProfilePath || null,
            refImage: st.refImage || null,
            captureImage: st.capImage || null,
          },
        })
        break
      case 'stop':
        await invoke('validator_stop')
        st.active = false
        st.capturing = false
        st.statusMsg = 'Stopped by user.'
        refreshUi()
        break
      case 'export-bundle': {
        const dst = await save({ defaultPath: 'luffy-diagnostic-bundle.zip', filters: [{ name: 'ZIP Archive', extensions: ['zip'] }] })
        if (typeof dst === 'string') {
          const out = await invoke<string>('validator_export_bundle', {
            reportPath: st.reportPath || null,
            destination: dst,
          })
          showNotice(`Exported diagnostic bundle to ${out}`)
        }
        break
      }
      case 'tpl-console-s':
      case 'tpl-console-x':
      case 'tpl-image-meta': {
        const kind = act === 'tpl-console-x' ? 'console-x' : act === 'tpl-image-meta' ? 'image-meta' : 'console-s'
        const defaultName = kind === 'image-meta' ? 'capture.png.meta.json' : `${kind}-reference-template.json`
        const dst = await save({ defaultPath: defaultName, filters: [{ name: 'JSON', extensions: ['json'] }] })
        if (typeof dst === 'string') {
          await invoke('validator_generate_template', { larpExe: cfg.paths.larpExe || '', kind, destination: dst })
          showNotice(`Saved template to ${dst}`)
        }
        break
      }
      case 'pick-log': {
        const chosen = await open({ title: 'Select Luffy Runtime Log', multiple: false })
        if (typeof chosen === 'string') { st.logPath = chosen; refreshUi() }
        break
      }
      case 'pick-jsonl': {
        const chosen = await open({ title: 'Select Validator Telemetry JSONL', multiple: false, filters: [{ name: 'JSONL', extensions: ['jsonl', 'json'] }] })
        if (typeof chosen === 'string') { st.validatorLogPath = chosen; refreshUi() }
        break
      }
      case 'pick-presentmon': {
        const chosen = await open({ title: 'Select PresentMon CSV', multiple: false, filters: [{ name: 'CSV', extensions: ['csv'] }] })
        if (typeof chosen === 'string') { st.presentmonCsv = chosen; refreshUi() }
        break
      }
      case 'pick-ref-profile': {
        const chosen = await open({ title: 'Select Xbox Reference Profile JSON', multiple: false, filters: [{ name: 'JSON', extensions: ['json'] }] })
        if (typeof chosen === 'string') {
          st.refProfilePath = chosen
          st.profiles = await invoke<any[]>('validator_profiles', { larpExe: cfg.paths.larpExe || '', referenceProfile: chosen })
          refreshUi()
        }
        break
      }
      case 'pick-ref-img': {
        const chosen = await open({ title: 'Select Xbox Reference Image', multiple: false, filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'bmp'] }] })
        if (typeof chosen === 'string') {
          st.refImage = chosen
          st.refPreviewUrl = await invoke<string>('validator_read_image_data_url', { path: chosen }).catch(() => '')
          refreshUi()
        }
        break
      }
      case 'pick-cap-img': {
        const chosen = await open({ title: 'Select Luffy Capture Image', multiple: false, filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'bmp'] }] })
        if (typeof chosen === 'string') {
          st.capImage = chosen
          st.capPreviewUrl = await invoke<string>('validator_read_image_data_url', { path: chosen }).catch(() => '')
          refreshUi()
        }
        break
      }
      case 'run-image-compare':
        if (st.refImage && st.capImage) {
          st.imageResult = await invoke('validator_compare_images', {
            larpExe: cfg.paths.larpExe || '',
            reference: st.refImage,
            capture: st.capImage,
            refMeta: st.refMeta || null,
            capMeta: st.capMeta || null,
          })
          if (st.imageResult?.heatmapPath) {
            st.heatmapPreviewUrl = await invoke<string>('validator_read_image_data_url', { path: st.imageResult.heatmapPath }).catch(() => '')
          }
          refreshUi()
        }
        break
      case 'pick-base-json': {
        const chosen = await open({ title: 'Select Baseline Validator JSON Report', multiple: false, filters: [{ name: 'JSON', extensions: ['json'] }] })
        if (typeof chosen === 'string') { st.baselineJson = chosen; refreshUi() }
        break
      }
      case 'pick-cand-json': {
        const chosen = await open({ title: 'Select Candidate Validator JSON Report', multiple: false, filters: [{ name: 'JSON', extensions: ['json'] }] })
        if (typeof chosen === 'string') { st.candidateJson = chosen; refreshUi() }
        break
      }
      case 'run-build-compare':
        if (st.baselineJson && st.candidateJson) {
          st.buildDiff = await invoke('validator_compare_builds', {
            larpExe: cfg.paths.larpExe || '',
            baseline: st.baselineJson,
            candidate: st.candidateJson,
          })
          await refreshValidatorReports(refreshUi)
        }
        break
      case 'open-reports-folder':
        await invoke('validator_open_reports_folder')
        break
      case 'refresh-reports':
        await refreshValidatorReports(refreshUi)
        break
      case 'insp-arm': {
        st.inspArmed = !st.inspArmed
        await invoke('validator_inspector_arm', {
          request: {
            armed: st.inspArmed,
            anomalies: st.inspAnomalies,
            autoCapture: st.inspAutoCapture,
            gpuPasses: st.inspGpuPasses,
            hotkeys: st.inspHotkeys,
            config: cfg,
          },
        })
        await refreshInspector(cfg, refreshUi, true)
        showNotice(st.inspArmed ? 'Luffy Inspector armed for next Play launch.' : 'Luffy Inspector disarmed for zero-overhead gameplay.')
        break
      }
      case 'insp-refresh':
        await refreshInspector(cfg, refreshUi, true)
        break
      case 'insp-capture-bug':
        await invoke('validator_inspector_command', {
          request: { action: 'capture_bug', reason: 'launcher_button', config: cfg },
        })
        showNotice('Triggered Inspector Bug Capture (screenshot + 30s rings + state).')
        setTimeout(() => { void refreshInspector(cfg, refreshUi, true) }, 700)
        break
      case 'insp-toggle-rec':
        await invoke('validator_inspector_command', {
          request: { action: 'toggle_recording', config: cfg },
        })
        setTimeout(() => { void refreshInspector(cfg, refreshUi, true) }, 400)
        break
      case 'insp-mark-scene':
        await invoke('validator_inspector_command', {
          request: { action: 'mark_scene', label: st.inspSceneLabel || null, config: cfg },
        })
        showNotice(`Marked Inspector scene${st.inspSceneLabel ? `: ${st.inspSceneLabel}` : ''}.`)
        setTimeout(() => { void refreshInspector(cfg, refreshUi, true) }, 400)
        break
      case 'insp-export-bundle':
        await invoke('validator_inspector_command', {
          request: { action: 'export_bundle', reason: 'launcher_export', config: cfg },
        })
        showNotice('Triggered Inspector Diagnostic Bundle export.')
        setTimeout(() => { void refreshInspector(cfg, refreshUi, true) }, 700)
        break
      case 'insp-apply-hotkeys':
        await invoke('validator_inspector_arm', {
          request: {
            armed: st.inspArmed,
            anomalies: st.inspAnomalies,
            autoCapture: st.inspAutoCapture,
            gpuPasses: st.inspGpuPasses,
            hotkeys: st.inspHotkeys,
            config: cfg,
          },
        })
        await invoke('validator_inspector_command', {
          request: { action: 'set_hotkeys', reason: st.inspHotkeys, config: cfg },
        }).catch(() => {})
        showNotice('Updated Luffy Inspector hotkey specification.')
        break
    }
  } catch (e) {
    st.active = false
    showNotice(e, true)
    refreshUi()
  }
  return true
}

export function handleValidatorInputChange(target: HTMLElement): boolean {
  if (target.id === 'val-mode-select' && target instanceof HTMLSelectElement) { st.mode = target.value as any; return true }
  if (target.id === 'val-guided-scene' && target instanceof HTMLSelectElement) { st.guidedScene = target.value as any; return true }
  if (target.id === 'val-bench-res' && target instanceof HTMLSelectElement) { st.benchResolution = target.value as any; return true }
  if (target.id === 'val-bench-rt' && target instanceof HTMLSelectElement) { st.benchRt = target.value as any; return true }
  if (target.id === 'val-bench-rec' && target instanceof HTMLSelectElement) { st.benchReconstruction = target.value as any; return true }
  if (target.id === 'val-opt-elevate' && target instanceof HTMLInputElement) { st.elevatePresentmon = target.checked; return true }
  if (target.id === 'val-opt-debug' && target instanceof HTMLInputElement) { st.debugLayer = target.checked; return true }
  if (target.id === 'val-opt-bench' && target instanceof HTMLInputElement) { st.benchPipelines = target.checked; return true }
  if (target.id === 'val-opt-matrix' && target instanceof HTMLInputElement) { st.includeMatrix = target.checked; return true }
  if (target.id === 'insp-opt-anomalies' && target instanceof HTMLInputElement) { st.inspAnomalies = target.checked; return true }
  if (target.id === 'insp-opt-autocap' && target instanceof HTMLInputElement) { st.inspAutoCapture = target.checked; return true }
  if (target.id === 'insp-opt-passes' && target instanceof HTMLInputElement) { st.inspGpuPasses = target.checked; return true }
  if (target.id === 'insp-hotkeys-input' && target instanceof HTMLInputElement) { st.inspHotkeys = target.value; return true }
  if (target.id === 'insp-scene-label' && target instanceof HTMLInputElement) { st.inspSceneLabel = target.value; return true }
  if (target.id === 'val-overlay-slider' && target instanceof HTMLInputElement) {
    const pct = Number(target.value)
    st.overlayOpacity = pct
    const img = document.getElementById('val-overlay-cap')
    const txt = document.getElementById('val-overlay-readout')
    if (img) img.style.opacity = String(pct / 100)
    if (txt) txt.textContent = `${pct}%`
    return true
  }
  return false
}
