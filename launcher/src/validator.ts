import { invoke } from '@tauri-apps/api/core'
import { open, save } from '@tauri-apps/plugin-dialog'
import { icons } from './controls'
import { esc } from './ui'
import type { Config } from './types'

export type ValidatorPage =
  | 'overview'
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

export interface ReportEntry {
  name: string
  path: string
  kind: string
  sizeBytes: number
  modifiedEpoch: number
}

// Validator state kept cleanly isolated so normal gameplay tabs stay lightweight.
const st = {
  page: 'overview' as ValidatorPage,
  mode: 'standalone' as 'standalone' | 'live' | 'reference',
  debugLayer: false,
  benchPipelines: true,
  includeMatrix: false,
  logPath: '',
  validatorLogPath: '',
  presentmonCsv: '',
  refProfilePath: '',
  refImage: '',
  capImage: '',
  refMeta: '',
  capMeta: '',
  baselineJson: '',
  candidateJson: '',
  active: false,
  statusMsg: 'Ready to run Luffy Accuracy & Performance Validator.',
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
}

export function isValidatorActive(): boolean {
  return st.active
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
      // Keep previous report if stdout wasn't pure JSON
    }
  }
  if (!payload.active && payload.failed) {
    showNotice(payload.message, true)
  } else if (!payload.active && payload.reportJson) {
    showNotice('Validation run complete.')
  }
  void refreshValidatorReports(refreshUi)
  refreshUi()
}

export async function ensureValidatorLoaded(cfg: Config, refreshUi: () => void): Promise<void> {
  if (st.initialized) return
  st.initialized = true
  try {
    const [profiles, reports] = await Promise.all([
      invoke<any[]>('validator_profiles', {
        larpExe: cfg.paths.larpExe || '',
        referenceProfile: st.refProfilePath || null,
      }).catch(() => null),
      invoke<ReportEntry[]>('validator_list_reports').catch(() => []),
    ])
    if (profiles) st.profiles = profiles
    st.reports = reports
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
    // Allow page to open cleanly even before validator binary is invoked
  }
  refreshUi()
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
  return `<span class="val-badge ${esc(s)}">${esc(status)}</span>`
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
          <button type="button" class="btn primary sm" data-val-action="start"${st.active ? ' disabled' : ''}>
            ${icons.play}<span>${st.active ? 'Running…' : 'Start Test'}</span>
          </button>
          <button type="button" class="btn sm" data-val-action="stop"${!st.active ? ' disabled' : ''}>
            ${icons.stop}<span>Stop Test</span>
          </button>
          <button type="button" class="btn sm" data-val-action="export-report"${!st.reportPath ? ' disabled' : ''}>
            ${icons.download}<span>Export Report</span>
          </button>
          <button type="button" class="btn sm" data-val-page="compare">
            ${icons.refresh}<span>Compare Builds</span>
          </button>
        </div>
        <span class="readiness-pill">
          <span class="dot ${st.active ? 'live' : st.report ? (st.report.graphics?.failed > 0 ? 'warn' : 'ok') : 'hollow'}"></span>
          <span>${esc(st.statusMsg)}</span>
        </span>
      </div>

      <div class="tabs-row">
        <div class="underline-tabs" role="tablist" aria-label="Validator sections">${tabsHtml}</div>
      </div>

      <div id="val-content">${body}</div>
    </div>`
}

function renderOverview(cfg: Config): string {
  const r = st.report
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
            <span class="setting-label">Validation Mode &amp; Instrumentation</span>
            <p class="setting-desc">Normal gameplay never incurs validator instrumentation overhead unless launched here or with LARP_VALIDATOR_LOG.</p>
          </div>
          <div class="setting-control-cell">
            <div class="select-wrap">
              <select class="select-native" id="val-mode-select">
                <option value="standalone"${st.mode === 'standalone' ? ' selected' : ''}>Standalone Synthetic GPU Tests</option>
                <option value="live"${st.mode === 'live' ? ' selected' : ''}>Live Luffy Runtime Diagnostics</option>
                <option value="reference"${st.mode === 'reference' ? ' selected' : ''}>Xbox Reference Comparison</option>
              </select>
              <span class="select-chevron">${icons.chevron}</span>
            </div>
          </div>
        </div>
        <div class="setting-row">
          <div class="val-checks-row">
            <label class="val-check-pill"><input type="checkbox" id="val-opt-debug"${st.debugLayer ? ' checked' : ''}> Enable D3D12 Debug Layer + GBV</label>
            <label class="val-check-pill"><input type="checkbox" id="val-opt-bench"${st.benchPipelines ? ' checked' : ''}> Isolated Pipeline Cold/Warm Bench</label>
            <label class="val-check-pill"><input type="checkbox" id="val-opt-matrix"${st.includeMatrix ? ' checked' : ''}> Resolution / Profile Matrix Sweep</label>
          </div>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <span class="setting-label">Runtime Cache Dir</span>
            <p class="setting-desc"><bdi dir="ltr">${esc(cfg.paths.cacheDir || 'Not configured in Game & Paths')}</bdi></p>
          </div>
          <div class="setting-control-cell">
            <button type="button" class="btn sm" data-val-action="pick-log">${icons.folder}<span>${st.logPath ? 'Runtime Log Set' : 'Attach Log'}</span></button>
            <button type="button" class="btn sm" data-val-action="pick-presentmon">${icons.folder}<span>${st.presentmonCsv ? 'PresentMon CSV Set' : 'Attach PresentMon CSV'}</span></button>
          </div>
        </div>
      </section>

      ${r ? `
      <div class="val-kpi-grid">
        <div class="val-kpi">
          <span class="val-kpi-label">Host GPU &amp; Driver</span>
          <span class="val-kpi-val">${esc(r.host?.adapter || 'Unknown')}</span>
          <span class="val-kpi-sub">Driver ${esc(r.host?.driverVersion || '?')} · ${esc(r.host?.dxrLabel || '')}</span>
        </div>
        <div class="val-kpi">
          <span class="val-kpi-label">Graphics Correctness</span>
          <span class="val-kpi-val">${g?.passed ?? 0} Pass / ${g?.failed ?? 0} Fail</span>
          <span class="val-kpi-sub">${g?.unverified ?? 0} Unverified live-scene checks</span>
        </div>
        <div class="val-kpi">
          <span class="val-kpi-label">Ray Tracing Lifecycle</span>
          <span class="val-kpi-val">${rt?.rtActive ? 'Active' : 'Inactive'} / ${rt?.rtOutputValidated ? 'Validated' : 'Unverified'}</span>
          <span class="val-kpi-sub">Req:${String(!!rt?.rtRequested)} Sup:${String(!!rt?.rtSupported)} · ${(rt?.rayqueryDispatchMs ?? 0).toFixed(3)} ms RQ</span>
        </div>
        <div class="val-kpi">
          <span class="val-kpi-label">DXGI VRAM &amp; Target</span>
          <span class="val-kpi-val">${fmtOpt(mem?.dedicatedUsedMb, ' MiB', 0)} / ${fmtOpt(mem?.dxgiBudgetMb, ' MiB', 0)}</span>
          <div class="val-bar-track"><div class="val-bar-fill" style="width:${vramPct.toFixed(1)}%"></div></div>
        </div>
        <div class="val-kpi">
          <span class="val-kpi-label">Performance (33.33 ms Budget)</span>
          <span class="val-kpi-val">${perf?.renderedFps != null ? `${perf.renderedFps.toFixed(1)} FPS` : 'Unverified'}</span>
          <span class="val-kpi-sub">${esc(perf?.bottleneck || 'No live trace')}</span>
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
      ` : `<div class="empty-state">Press <b>Start Test</b> above to run live D3D12, DXR, memory, pipeline and performance validation.</div>`}
    </div>`
}

function renderReference(): string {
  const list = st.profiles ?? []
  if (!list.length) return `<div class="empty-state">Reference profiles unavailable — ensure luffy-validator.exe is built.</div>`
  const keys = list[0]?.fields ?? []
  return `
    <div class="val-shell">
      <div class="val-toolbar">
        <span class="card-title">Xbox Series S / Series X vs Luffy Profiles</span>
        <button type="button" class="btn sm" data-val-action="pick-ref-profile">${icons.upload}<span>Import Console Reference JSON</span></button>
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
  if (!rt) return `<div class="empty-state">Run validation to verify DXR Tier, BLAS/TLAS construction, RayQuery outputs and GPU pass timings.</div>`
  return `
    <div class="val-shell">
      <div class="val-kpi-grid">
        <div class="val-kpi"><span class="val-kpi-label">RT Requested</span><span class="val-kpi-val">${rt.rtRequested ? badge('pass') : badge('fail')}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">RT Supported</span><span class="val-kpi-val">${rt.rtSupported ? badge('pass') : badge('fail')}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">RT Active</span><span class="val-kpi-val">${rt.rtActive ? badge('pass') : badge('fail')}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">RT Output Validated</span><span class="val-kpi-val">${rt.rtOutputValidated ? badge('pass') : badge('fail')}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Live Title RT State</span><span class="val-kpi-val">${badge(rt.liveRuntimeRtStatus)}</span><span class="val-kpi-sub">${esc(rt.liveRuntimeDetail)}</span></div>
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
  if (!p) return `<div class="empty-state">Run validation (with Cache Dir configured) to inspect the 88,497 pipelines &amp; cold/warm benchmarks.</div>`
  return `
    <div class="val-shell">
      <div class="val-kpi-grid">
        <div class="val-kpi"><span class="val-kpi-label">Discovered Pipelines</span><span class="val-kpi-val">${p.totalDiscovered.toLocaleString()}</span><span class="val-kpi-sub">${p.cachePresent ? esc(p.cacheDir || '') : 'No cache dir scanned'}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Unique / Duplicates</span><span class="val-kpi-val">${p.uniqueKeys.toLocaleString()} / ${p.duplicateRequests.toLocaleString()}</span><span class="val-kpi-sub">Canonical dedup candidates: ${p.canonicalDedupCandidates.toLocaleString()}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Required vs Speculative</span><span class="val-kpi-val">${p.requiredDrawnOrCompute.toLocaleString()} / ${p.speculativeUnused.toLocaleString()}</span><span class="val-kpi-sub">Gfx:${p.graphicsPipelines} Mesh:${p.meshPipelines} CS:${p.computePipelines}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Blobs &amp; Shaders on Disk</span><span class="val-kpi-val">${p.cachedBlobsCount.toLocaleString()} blobs</span><span class="val-kpi-sub">${p.cachedBlobsMb.toFixed(1)} MiB PSO · ${p.shaderCacheMb.toFixed(1)} MiB DXIL</span></div>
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
        <p class="setting-desc">${esc(m.detail)} | Pressure events observed: ${m.livePressureEvents} | Max pressure level: ${m.liveMaxPressureLevel} | Leak suspected: ${String(m.leakSuspected)}</p>
      </div></div></section>
    </div>`
}

function renderPerformance(): string {
  const p = st.report?.performance
  if (!p) return `<div class="empty-state">Run validation (optionally with a PresentMon CSV or live runtime log) to analyze frame pacing.</div>`
  return `
    <div class="val-shell">
      <div class="val-kpi-grid">
        <div class="val-kpi"><span class="val-kpi-label">Rendered FPS (Not FG)</span><span class="val-kpi-val">${fmtOpt(p.renderedFps, ' FPS', 1)}</span><span class="val-kpi-sub">Displayed: ${fmtOpt(p.displayedFps, ' FPS', 1)} · ${badge(p.status)}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Frame Time Avg / P95 / P99</span><span class="val-kpi-val">${fmtOpt(p.avgFrameMs, ' ms')}</span><span class="val-kpi-sub">P95: ${fmtOpt(p.p95FrameMs, ' ms')} · P99: ${fmtOpt(p.p99FrameMs, ' ms')}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">1% Low / 0.1% Low</span><span class="val-kpi-val">${fmtOpt(p.low1PctFps, ' FPS', 1)} / ${fmtOpt(p.low01PctFps, ' FPS', 1)}</span><span class="val-kpi-sub">&gt; 33.33 ms misses: ${fmtOpt(p.over3333MsPct, '%', 1)}</span></div>
        <div class="val-kpi"><span class="val-kpi-label">Bottleneck Diagnosis</span><span class="val-kpi-val" style="font-size:14px">${esc(p.bottleneck)}</span><span class="val-kpi-sub">Synthetic queue pacing (${p.syntheticQueueFrames}f): ${p.syntheticAvgSubmitMs.toFixed(3)} ms</span></div>
      </div>

      <section class="card">
        <div class="setting-row"><span class="card-title">External Profiling &amp; Capture Integrations</span></div>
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
            <span class="setting-label">Xbox Reference Screenshot</span>
            <p class="setting-desc"><bdi dir="ltr">${esc(st.refImage || 'Not selected')}</bdi></p>
          </div>
          <button type="button" class="btn sm" data-val-action="pick-ref-img">${icons.folder}<span>Choose Reference</span></button>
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

function renderReports(): string {
  return `
    <div class="val-shell">
      <div class="val-toolbar">
        <span class="card-title">Saved Validator Reports (${st.reports.length})</span>
        <div class="val-toolbar-group">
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
    refreshUi()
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
      case 'start':
        st.active = true
        st.statusMsg = 'Starting Luffy Validator…'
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
            referenceProfile: st.refProfilePath || null,
            refImage: st.refImage || null,
            captureImage: st.capImage || null,
          },
        })
        break
      case 'stop':
        await invoke('validator_stop')
        st.active = false
        st.statusMsg = 'Stopped by user.'
        refreshUi()
        break
      case 'export-report':
        if (st.reportPath) {
          const dst = await save({ defaultPath: st.reportPath.split(/[\\/]/).pop() || 'luffy-validator-report.json' })
          if (typeof dst === 'string') {
            await invoke('validator_export_report', { source: st.reportPath, destination: dst })
            showNotice(`Exported report to ${dst}`)
          }
        }
        break
      case 'pick-log': {
        const chosen = await open({ title: 'Select Luffy Runtime Log', multiple: false })
        if (typeof chosen === 'string') { st.logPath = chosen; refreshUi() }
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
    }
  } catch (e) {
    st.active = false
    showNotice(e, true)
    refreshUi()
  }
  return true
}

export function handleValidatorInputChange(target: HTMLElement): boolean {
  if (target.id === 'val-mode-select' && target instanceof HTMLSelectElement) {
    st.mode = target.value as any
    return true
  }
  if (target.id === 'val-opt-debug' && target instanceof HTMLInputElement) {
    st.debugLayer = target.checked
    return true
  }
  if (target.id === 'val-opt-bench' && target instanceof HTMLInputElement) {
    st.benchPipelines = target.checked
    return true
  }
  if (target.id === 'val-opt-matrix' && target instanceof HTMLInputElement) {
    st.includeMatrix = target.checked
    return true
  }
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
