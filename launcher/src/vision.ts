import { invoke } from '@tauri-apps/api/core'
import { save } from '@tauri-apps/plugin-dialog'
import { esc } from './ui'

interface VisionStatus {
  control: { enabled: boolean, interval_secs: number, hotkey: string, max_frames: number }
  count: number
  latest: string | null
  directory: string
  detail: null | {
    frame?: number
    screenshot?: string
    observations?: string[]
    comparison?: { frame_gap: number, ssim: number, changed_fraction: number }
    mcpServers?: unknown
  }
}

let status: VisionStatus | undefined
let busy = false
let message = ''
let preview = ''
let clientConfig = ''

export function renderVision(playing = false): string {
  const button = (kind: string, label: string, disabled = false, primary = false) =>
    `<button type="button" data-vision="${kind}" class="btn sm${primary ? ' primary' : ''}"${busy || disabled ? ' disabled' : ''}>${label}</button>`
  if (!status) return `<div class="val-toolbar">Select Luffy.exe in Settings to load Vision. ${button('status', 'Refresh')}</div>`
  const { control, count, latest, directory, detail } = status
  const { enabled, interval_secs, hotkey, max_frames } = control
  const option = (value: string | number, selected: string | number, label = String(value)) =>
    `<option value="${value}"${value === selected ? ' selected' : ''}>${label}</option>`
  const comparison = detail?.comparison
  return `
    <div class="val-shell vision">
      <div class="val-capture-bar">
        <div>
          <strong>${enabled ? (playing ? 'Monitoring requested' : 'Armed for next play') : 'Monitoring off'}</strong>
          <div class="val-kpi-sub">${count} saved frames ${latest ? ' · ' + esc(latest) : ''}</div>
        </div>
        <div class="val-toolbar-group">
          ${button('status', 'Refresh')}
          ${button(enabled ? 'stop' : 'start', enabled ? 'Stop monitoring' : 'Start monitoring', false, true)}
        </div>
      </div>
      <section class="val-kpi">
        <strong>Game output only</strong>
        <p class="val-kpi-sub">Monitoring stops when play ends. Older captures rotate out when the frame limit is reached.</p>
        <div class="val-toolbar-group">
          <label>Interval <select id="vision-interval" class="select-native">
            ${[0, 1, 3, 5, 10, 30].map(n => option(n, interval_secs, n ? n + ' s' : 'Manual')).join('')}
          </select></label>
          <label>Mark bug <select id="vision-key" class="select-native">
            ${Array.from({ length: 12 }, (_, i) => option('F' + (i + 1), hotkey)).join('')}
          </select></label>
          <label>Keep frames <input class="select-native" id="vision-limit" type="number" min="1" max="120" required value="${max_frames}"></label>
          ${button('apply', 'Apply')}
        </div>
        <div class="val-toolbar-group">
          ${button('capture', 'Capture current frame', !playing || !enabled)}
          ${button('sequence', 'Record motion sequence', !playing || !enabled)}
          ${button('analyze', 'Analyze rendering')}
          ${button('inspect', 'Inspect ray tracing')}
          ${button('export', 'Export diagnostic bundle')}
        </div>
        <div class="val-kpi-sub">${esc(directory)}</div>
        <div role="status">${busy ? 'Working…' : esc(message)}</div>
      </section>
      ${detail && !detail.mcpServers ? `
        <section class="val-kpi">
          <strong>Frame ${esc(detail.frame)}</strong>
          ${preview ? `<img src="${esc(preview)}" alt="Captured game output">` : ''}
          ${comparison ? `<div>${esc(comparison.frame_gap)} frames apart · SSIM ${esc(comparison.ssim.toFixed(4))} · ${esc((100 * comparison.changed_fraction).toFixed(1))}% changed</div>` : ''}
          ${detail.observations?.map(o => `<p>${esc(o)}</p>`).join('') ?? ''}
          <p class="val-kpi-sub">Motion can change pixels. RT counters alone cannot verify shadow accuracy.</p>
          <details${detail.observations ? '' : ' open'}><summary>Recorded evidence</summary><pre>${esc(JSON.stringify(detail, null, 2))}</pre></details>
        </section>` : ''}
      <section class="val-kpi">
        <strong>Local AI agent</strong>
        <p class="val-kpi-sub">Stdio access is read-only. Your agent may forward diagnostics to its provider. Keep images disabled unless you approve sharing gameplay.</p>
        <div class="val-toolbar-group">
          ${button('connect', 'Connect local AI agent')}
          ${button('images', 'Allow gameplay images and generate config')}
        </div>
        ${clientConfig ? `<p>Paste into your MCP client configuration and restart the client.</p><pre>${esc(clientConfig)}</pre>${button('copy', 'Copy configuration')}` : ''}
      </section>
    </div>`
}

export async function runVision(kind: string, larpExe: string, draw: () => void): Promise<void> {
  if (busy) return
  if (kind === 'copy') {
    await navigator.clipboard.writeText(clientConfig)
    message = 'Configuration copied'
    draw()
    return
  }
  let action: Record<string, unknown> = { kind }
  if (kind === 'start' || kind === 'apply' || kind === 'stop') {
    if (!status) return
    const field = (name: string) => document.getElementById('vision-' + name) as HTMLInputElement
    if (kind !== 'stop' && !field('limit').reportValidity()) return
    const control = kind === 'stop' ? { ...status.control, enabled: false } : {
      enabled: kind === 'start' || status.control.enabled,
      interval_secs: Number(field('interval').value),
      hotkey: field('key').value,
      max_frames: Number(field('limit').value),
    }
    action = { kind: 'configure', control }
  } else if (kind === 'export') {
    const destination = await save({ defaultPath: 'luffy-vision.zip', filters: [{ name: 'Vision bundle', extensions: ['zip'] }] })
    if (!destination) return
    action = { kind, destination }
  } else if (kind === 'connect' || kind === 'images') {
    action = { kind: 'connect', images: kind === 'images' }
  }
  if (kind === 'status') status = undefined
  busy = true
  message = preview = clientConfig = ''
  draw()
  try {
    status = await invoke<VisionStatus>('vision_action', { larpExe, action })
    if (status.detail?.mcpServers) clientConfig = JSON.stringify(status.detail, null, 2)
    if (kind === 'capture' || kind === 'sequence') message = 'Request queued. Refresh to see saved frames.'
    if (kind === 'export') message = 'Diagnostic bundle saved'
    if (kind === 'apply') message = 'Capture settings saved'
    const screenshot = status.detail?.screenshot
    if (kind === 'analyze' && screenshot && /^frame-\d+\.png$/.test(screenshot)) {
      const path = status.directory + '/' + screenshot
      preview = await invoke<string>('validator_read_image_data_url', { path }).catch(() => '')
    }
  } finally {
    busy = false
    draw()
  }
}

