export type ChimeKind = 'focusEnd' | 'breakEnd' | 'sessionComplete' | 'eyeBreakStart' | 'eyeBreakEnd';

interface ToneStep {
  frequency: number;
  delaySec: number;
  durationSec: number;
  gain: number;
  type: OscillatorType;
}

const CHIME_PATTERNS: Record<ChimeKind, ToneStep[]> = {
  focusEnd: [
    { frequency: 523.25, delaySec: 0, durationSec: 0.28, gain: 0.16, type: 'sine' },
    { frequency: 659.25, delaySec: 0.16, durationSec: 0.34, gain: 0.16, type: 'sine' },
    { frequency: 783.99, delaySec: 0.34, durationSec: 0.45, gain: 0.14, type: 'sine' },
  ],
  breakEnd: [
    { frequency: 659.25, delaySec: 0, durationSec: 0.24, gain: 0.15, type: 'triangle' },
    { frequency: 523.25, delaySec: 0.18, durationSec: 0.36, gain: 0.14, type: 'triangle' },
  ],
  sessionComplete: [
    { frequency: 523.25, delaySec: 0, durationSec: 0.24, gain: 0.16, type: 'sine' },
    { frequency: 659.25, delaySec: 0.14, durationSec: 0.24, gain: 0.16, type: 'sine' },
    { frequency: 783.99, delaySec: 0.28, durationSec: 0.26, gain: 0.16, type: 'sine' },
    { frequency: 1046.5, delaySec: 0.44, durationSec: 0.55, gain: 0.18, type: 'sine' },
  ],
  eyeBreakStart: [
    { frequency: 440, delaySec: 0, durationSec: 0.22, gain: 0.12, type: 'sine' },
    { frequency: 587.33, delaySec: 0.16, durationSec: 0.3, gain: 0.12, type: 'sine' },
  ],
  eyeBreakEnd: [
    { frequency: 587.33, delaySec: 0, durationSec: 0.22, gain: 0.12, type: 'sine' },
    { frequency: 440, delaySec: 0.16, durationSec: 0.28, gain: 0.1, type: 'sine' },
  ],
};

class ChimeEngine {
  private ctx: AudioContext | null = null;

  private ensureContext(): AudioContext | null {
    if (typeof window === 'undefined') return null;
    const AudioCtx = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return null;
    if (!this.ctx) {
      this.ctx = new AudioCtx();
    }
    if (this.ctx.state === 'suspended') {
      void this.ctx.resume().catch(() => undefined);
    }
    return this.ctx;
  }

  /** Call on user interaction to unlock Web Audio on iOS/mobile WebViews. */
  unlock(): void {
    this.ensureContext();
  }

  play(kind: ChimeKind): void {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const steps = CHIME_PATTERNS[kind];
    const baseTime = ctx.currentTime + 0.02;

    for (const step of steps) {
      const osc = ctx.createOscillator();
      const gainNode = ctx.createGain();
      osc.type = step.type;
      osc.frequency.setValueAtTime(step.frequency, baseTime + step.delaySec);

      gainNode.gain.setValueAtTime(0.0001, baseTime + step.delaySec);
      gainNode.gain.exponentialRampToValueAtTime(step.gain, baseTime + step.delaySec + 0.02);
      gainNode.gain.exponentialRampToValueAtTime(0.0001, baseTime + step.delaySec + step.durationSec);

      osc.connect(gainNode);
      gainNode.connect(ctx.destination);

      osc.start(baseTime + step.delaySec);
      osc.stop(baseTime + step.delaySec + step.durationSec + 0.02);
    }
  }
}

export const chimeEngine = new ChimeEngine();
