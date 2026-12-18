import { esc } from './ui'

export interface TutorialStep {
  id: string
  badge: string
  title: string
  summary: string
  bullets: string[]
  tab?: 'Play' | 'Settings' | 'Vision' | 'Validator' | 'Setup'
  tabLabel?: string
}

const STORAGE_KEY = 'luffy.tutorial.v3.seen'

export const TUTORIAL_STEPS: TutorialStep[] = [
  {
    id: 'welcome',
    badge: 'Step 1 of 5 · Welcome',
    title: 'Welcome to Luffy v3',
    summary:
      'Luffy is a Windows x64 + NVIDIA RTX compatibility runtime (Direct3D 12 & DXR) with progressive shader/pipeline compilation.',
    bullets: [
      'First launch compiles only the pipelines needed for the frames you render—no more 50-minute upfront stalls.',
      'Series S and Series X reference profiles preserve guest console rendering semantics and hardware ray tracing.',
      'You can replay this guide anytime from the Tutorial button in the top bar.',
    ],
  },
  {
    id: 'paths',
    badge: 'Step 2 of 5 · Paths & Setup',
    title: 'Set Your Game & Runtime Folders',
    summary:
      'Point WaveLauncher to your game directory and verify that all runtime files and shader replacements are intact.',
    bullets: [
      'Use Game folder to select the directory containing game_scarlett_master.exe.',
      'Luffy.exe is auto-detected when placed beside Luffy.Launcher.exe.',
      'Open Settings → Game & Paths to verify file hashes, inspect caches, or check for signed updates.',
    ],
    tab: 'Settings',
    tabLabel: 'Open Settings',
  },
  {
    id: 'graphics',
    badge: 'Step 3 of 5 · Graphics & Profiles',
    title: 'Pick a Profile & Customize Everything',
    summary:
      'Choose a console reference preset or tune resolution, ray tracing, upscaling, and color calibration.',
    bullets: [
      'Xbox Series S / Series X Reference profiles keep hardware RT enabled and disable forced DLSS or frame generation.',
      'Performance profile prioritizes smooth frame pacing while keeping visual fidelity intact.',
      'Color Calibration lets you fine-tune brightness, contrast, gamma, sharpening, and view test patterns.',
    ],
    tab: 'Settings',
    tabLabel: 'Review Graphics',
  },
  {
    id: 'vision',
    badge: 'Step 4 of 5 · Luffy Vision & MCP',
    title: 'Capture Bugs & Connect Local AI Agents',
    summary:
      'Luffy Vision records opt-in rolling gameplay frames, telemetry, and 6-frame motion sequences without stalling the game.',
    bullets: [
      'Click Start monitoring in the Vision tab to capture frames every 5s (configurable 1s–30s) or press F8 in-game.',
      'Use Record motion sequence when reproducing shadow stepping, ghosting, or blur.',
      'Click Connect local AI agent to copy a read-only stdio MCP config for luffy-vision.exe (images stay off unless you opt in).',
    ],
    tab: 'Vision',
    tabLabel: 'Open Vision',
  },
  {
    id: 'launch',
    badge: 'Step 5 of 5 · Validate & Play',
    title: 'Validate Your GPU & Launch',
    summary:
      'Run standalone D3D12/DXR checks or jump straight into Story or Sandbox mode.',
    bullets: [
      'Validator runs synthetic GPU/DXR checks, PresentMon frame pacing, and build comparisons.',
      'Prepare Shaders (optional) pre-warms pipelines before gameplay if you want minimal first-run stutter.',
      'Click Play in the bottom bar whenever you are ready.',
    ],
    tab: 'Play',
    tabLabel: 'Go to Play',
  },
]

let tutorialOpen = false
let tutorialIndex = 0

export function isTutorialOpen(): boolean {
  return tutorialOpen
}

export function shouldAutoOpenTutorial(storage: Pick<Storage, 'getItem'> | undefined = globalThis.localStorage): boolean {
  try {
    return storage?.getItem(STORAGE_KEY) !== '1'
  } catch {
    return false
  }
}

export function markTutorialSeen(storage: Pick<Storage, 'setItem'> | undefined = globalThis.localStorage): void {
  try {
    storage?.setItem(STORAGE_KEY, '1')
  } catch {
    // Ignore storage errors in restricted environments.
  }
}

export function openTutorial(step = 0): void {
  tutorialOpen = true
  tutorialIndex = Math.max(0, Math.min(step, TUTORIAL_STEPS.length - 1))
}

export function closeTutorial(markSeen = true): void {
  tutorialOpen = false
  if (markSeen) markTutorialSeen()
}

export function stepTutorial(delta: number): void {
  const next = tutorialIndex + delta
  if (next >= TUTORIAL_STEPS.length) {
    closeTutorial(true)
    return
  }
  tutorialIndex = Math.max(0, next)
}

export function setTutorialStep(index: number): void {
  tutorialIndex = Math.max(0, Math.min(index, TUTORIAL_STEPS.length - 1))
}

export function renderTutorialModal(): string {
  if (!tutorialOpen) return ''
  const step = TUTORIAL_STEPS[tutorialIndex] ?? TUTORIAL_STEPS[0]
  const isFirst = tutorialIndex === 0
  const isLast = tutorialIndex === TUTORIAL_STEPS.length - 1

  return `
    <div class="tutorial-backdrop" id="tutorial-backdrop" data-action="tutorial-close"></div>
    <section class="tutorial-modal" id="tutorial-modal" role="dialog" aria-modal="true" aria-labelledby="tutorial-title">
      <div class="tutorial-head">
        <span class="tutorial-badge">${esc(step.badge)}</span>
        <button type="button" class="btn sm icon-only ghost" data-action="tutorial-close" aria-label="Close tutorial">✕</button>
      </div>
      <div class="tutorial-body">
        <h2 id="tutorial-title">${esc(step.title)}</h2>
        <p class="tutorial-summary">${esc(step.summary)}</p>
        <ul class="tutorial-list">
          ${step.bullets.map(item => `<li>${esc(item)}</li>`).join('')}
        </ul>
        <div class="tutorial-dots" role="tablist" aria-label="Tutorial steps">
          ${TUTORIAL_STEPS.map(
            (s, i) => `
              <button type="button" class="tutorial-dot ${i === tutorialIndex ? 'active' : ''}"
                data-action="tutorial-goto" data-tutorial-step="${i}"
                aria-label="${esc(s.title)}" aria-selected="${i === tutorialIndex}"></button>`,
          ).join('')}
        </div>
      </div>
      <div class="tutorial-foot">
        <button type="button" class="btn sm ghost" data-action="tutorial-close">Skip</button>
        <div class="tutorial-foot-actions">
          ${
            step.tab && step.tabLabel
              ? `<button type="button" class="btn sm" data-action="tutorial-jump" data-tutorial-tab="${step.tab}">${esc(step.tabLabel)}</button>`
              : ''
          }
          <button type="button" class="btn sm" data-action="tutorial-prev" ${isFirst ? 'disabled' : ''}>Back</button>
          <button type="button" class="btn sm primary" data-action="tutorial-next">${isLast ? 'Finish' : 'Next'}</button>
        </div>
      </div>
    </section>
  `
}
