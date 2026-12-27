// js/visualizer.js
import { visualizerSettings } from './storage.ts';
import { audioContextManager } from './audio-context.ts';

export class Visualizer {
  canvas: HTMLCanvasElement;
  ctx: any;
  audio: HTMLAudioElement;
  audioContext: AudioContext | null;
  analyser: AnalyserNode | null;
  isActive: boolean;
  animationId: number | null;
  activePresetKey: string;
  bufferLength: number;
  dataArray: Uint8Array<ArrayBuffer> | null;
  stats: Record<string, any>;
  _lastPrimaryColor: string;
  _resizeBound: () => void;
  _backgroundPaused: boolean;
  presets: Record<string, any>;
  _currentContextType: string | undefined;
  _currentManagesOwnContext: boolean;
  _visibilityBound: () => void;

  constructor(canvas: HTMLCanvasElement, audio: HTMLAudioElement) {
    this.canvas = canvas;
    this.ctx = null;
    this.audio = audio;
    this.audioContext = null;
    this.analyser = null;
    this.isActive = false;
    this.animationId = null;
    this.presets = {};
    this.activePresetKey = visualizerSettings.getPreset();

    // ---- AUDIO BUFFERS (REUSED) ----
    this.bufferLength = 0;
    this.dataArray = null;

    // ---- STATS (REUSED OBJECT) ----
    this.stats = {
      kick: 0,
      intensity: 0,
      energyAverage: 0.3,
      lastBeatTime: 0,
      lastIntensity: 0,
      upbeatSmoother: 0,
      sensitivity: 0.5,
      primaryColor: '#ffffff',
      mode: '',
    };

    // ---- CACHED STATE ----
    this._lastPrimaryColor = '';
    this._resizeBound = () => this.resize();
    this._backgroundPaused = false;
    this._currentManagesOwnContext = false;

    // Pause animation loop when the app is backgrounded so the analyser's
    // FFT reads don't compete with the EQ biquad filter chain for audio
    // thread time - the main cause of audio skipping with AutoEQ in background.
    this._visibilityBound = () => {
      if (document.visibilityState === 'hidden' && this.isActive) {
        this._backgroundPaused = true;
        if (this.animationId) {
          cancelAnimationFrame(this.animationId);
          this.animationId = null;
        }
      } else if (document.visibilityState === 'visible' && this._backgroundPaused) {
        this._backgroundPaused = false;
        if (this.isActive && !this.animationId) {
          this.animate();
        }
      }
    };
    document.addEventListener('visibilitychange', this._visibilityBound);
  }

  /**
   * Load a single preset module on demand so the first visualizer opens immediately.
   */
  async ensurePreset(key: string) {
    const normalized = key === 'unknown-pleasures' ? 'unknown_pleasures_webgl' : key;
    if (this.presets[normalized]) {
      return this.presets[normalized];
    }

    let instance: any = null;
    switch (normalized) {
      case 'lcd':
        instance = new (await import('./visualizers/lcd.ts')).LCDPreset();
        break;
      case 'unknown_pleasures_webgl':
        instance = new (await import('./visualizers/unknown-pleasures-webgl.ts')).UnknownPleasuresWebGL();
        break;
      case 'butterchurn':
        instance = new (await import('./visualizers/butterchurn.ts')).ButterchurnPreset();
        break;
      case 'kawarp':
        instance = new (await import('./visualizers/kawarp.ts')).KawarpPreset();
        break;
      default:
        instance = this.presets['lcd'] || new (await import('./visualizers/lcd.ts')).LCDPreset();
        this.presets['lcd'] = instance;
        return instance;
    }

    this.presets[normalized] = instance;
    if (normalized === 'unknown_pleasures_webgl') {
      this.presets['unknown-pleasures'] = instance;
    }
    return instance;
  }

  async initPresets() {
    await this.ensurePreset(this.activePresetKey);
  }

  updateDimming() {
    if (!this.canvas || !this.canvas.parentElement) return;
    const dimAmount = visualizerSettings.getDimAmount();
    this.canvas.parentElement.style.opacity = dimAmount.toString();
  }

  get activePreset() {
    return this.presets?.[this.activePresetKey] || this.presets?.['lcd'] || null;
  }

  async init() {
    // Ensure shared audio context is initialized
    if (!audioContextManager.isReady()) {
      audioContextManager.init(this.audio);
    }

    this.audioContext = audioContextManager.getAudioContext();
    this.analyser = audioContextManager.getAnalyser();

    this.bufferLength = this.analyser?.frequencyBinCount || 512;
    if (!this.dataArray || this.dataArray.length !== this.bufferLength) {
      this.dataArray = new Uint8Array(this.bufferLength);
    }
  }

  /**
   * Get the shared AudioContext for external use
   */
  getAudioContext() {
    return this.audioContext;
  }

  /**
   * Get the source node
   */
  getSourceNode() {
    return audioContextManager.getSourceNode();
  }

  initContext(forceClone = false) {
    const preset = this.activePreset || {};
    const type = preset.contextType || '2d';
    const managesOwn = !!preset.managesOwnContext;
    const currentType = this._currentContextType;

    // Clone the canvas to get a fresh context when switching context types,
    // or when switching to/from a preset that manages its own WebGL context
    const needsClone =
      forceClone ||
      (this.ctx && currentType !== type) ||
      (!this.ctx && currentType && currentType !== type) ||
      (currentType !== undefined && this._currentManagesOwnContext !== managesOwn) ||
      (currentType !== undefined && this._currentManagesOwnContext && managesOwn);

    if (needsClone) {
      const parent = this.canvas.parentElement;
      const newCanvas = this.canvas.cloneNode(true) as HTMLCanvasElement;
      parent?.replaceChild(newCanvas, this.canvas);
      this.canvas = newCanvas;
      this.ctx = null;
    }

    this._currentManagesOwnContext = managesOwn;

    // Kawarp and Butterchurn grab their own WebGL context, so we skip this
    if (managesOwn) {
      this._currentContextType = type;
      return;
    }

    if (this.ctx) return;

    if (type === 'webgl') {
      this.ctx =
        this.canvas.getContext('webgl2', {
          alpha: true,
          antialias: true,
          preserveDrawingBuffer: true,
          premultipliedAlpha: false,
        }) ||
        this.canvas.getContext('webgl', {
          alpha: true,
          antialias: true,
          preserveDrawingBuffer: true,
          premultipliedAlpha: false,
        });
    } else {
      this.ctx = this.canvas.getContext('2d');
    }

    this._currentContextType = type;
  }

  async start() {
    if (this.isActive) return true;

    if (!this.ctx) {
      this.initContext();
    }
    if (!this.audioContext && !this.analyser) {
      await this.init();
    }

    const canRunWithoutAnalyser = !!this.activePreset?.managesOwnContext;
    if (!this.analyser && !canRunWithoutAnalyser) {
      return false;
    }

    this.isActive = true;

    if (this.audioContext?.state === 'suspended') {
      await this.audioContext.resume();
    }

    this.updateDimming();

    // Set canvas dimensions before preset init so WebGL framebuffers are created at correct size
    this.resize();
    window.addEventListener('resize', this._resizeBound);
    this.canvas.style.display = 'block';

    // Initialize presets that need lazy init (Butterchurn, Kawarp)
    if (this.activePreset.lazyInit) {
      const sourceNode = audioContextManager.getSourceNode();
      await this.activePreset.lazyInit(this.canvas, this.audioContext, sourceNode);
      if (!this.isActive) return false;
      this.resize();
    }

    if (this.activePreset.managesOwnContext && this.activePreset.isInitialized === false) {
      this.isActive = false;
      this.canvas.style.display = 'none';
      window.removeEventListener('resize', this._resizeBound);
      return false;
    }

    this.animate();
    return true;
  }

  stop() {
    this.isActive = false;

    if (this.animationId) {
      cancelAnimationFrame(this.animationId);
      this.animationId = null;
    }

    window.removeEventListener('resize', this._resizeBound);

    if (this.ctx && this.ctx.clearRect) {
      this.ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
    }

    this.canvas.style.display = 'none';
  }

  resize() {
    const w = window.innerWidth;
    const h = window.innerHeight;

    if (!this.activePreset?.managesOwnContext) {
      if (this.canvas.width !== w) this.canvas.width = w;
      if (this.canvas.height !== h) this.canvas.height = h;
    }

    if (this.activePreset?.resize) {
      this.activePreset.resize(w, h);
    }
  }

  animate = () => {
    if (!this.isActive) return;
    this.animationId = requestAnimationFrame(this.animate);

    const stats = this.stats;

    if (this.analyser && this.dataArray && this.audioContext) {
      this.analyser.getByteFrequencyData(this.dataArray);

      const volume = 10 * Math.max(this.audio.volume, 0.1);
      const binSize = this.audioContext.sampleRate / this.analyser.fftSize;
      const startBin = 1;
      let numBins = Math.floor(250 / binSize);
      if (numBins < 1) numBins = 1;

      let maxVal = 0;
      for (let i = 0; i < numBins && startBin + i < this.dataArray.length; i++) {
        const val = this.dataArray[startBin + i];
        if (val > maxVal) maxVal = val;
      }

      const bass = maxVal / 255 / volume;
      const intensity = bass * bass * 10;

      stats.energyAverage = stats.energyAverage * 0.99 + intensity * 0.01;
      stats.upbeatSmoother = stats.upbeatSmoother * 0.92 + intensity * 0.08;

      let sensitivity = visualizerSettings.getSensitivity();
      if (visualizerSettings.isSmartIntensityEnabled()) {
        if (stats.energyAverage > 0.4) {
          sensitivity = 0.7;
        } else if (stats.energyAverage > 0.2) {
          sensitivity = 0.1 + ((stats.energyAverage - 0.2) / 0.2) * 0.6;
        } else {
          sensitivity = 0.1;
        }
      }

      const now = performance.now();
      const threshold = stats.energyAverage < 0.3 ? 0.5 + (0.3 - stats.energyAverage) * 2 : 0.5;

      if (intensity > threshold * 0.7) {
        if (intensity > stats.lastIntensity + 0.03 && now - stats.lastBeatTime > 50) {
          stats.kick = 1.0;
          stats.lastBeatTime = now;
        } else if (stats.upbeatSmoother > 0.6 && stats.energyAverage > 0.4) {
          const upbeatLevel = (stats.upbeatSmoother - 0.6) / 0.4;
          if (stats.kick < upbeatLevel) {
            stats.kick = upbeatLevel;
          } else {
            stats.kick *= 0.95;
          }
        } else {
          stats.kick *= 0.9;
        }
      } else {
        stats.kick *= 0.95;
      }

      stats.lastIntensity = intensity;
      stats.intensity = intensity;
      stats.sensitivity = sensitivity;
    } else {
      stats.kick *= 0.92;
      stats.intensity *= 0.92;
      stats.energyAverage *= 0.98;
      stats.upbeatSmoother *= 0.95;
      stats.sensitivity = visualizerSettings.getSensitivity();
      this.dataArray?.fill(0);
    }

    // ===== COLORS (CACHED) =====
    const color = getComputedStyle(document.documentElement).getPropertyValue('--primary').trim() || '#ffffff';

    if (color !== this._lastPrimaryColor) {
      stats.primaryColor = color;
      this._lastPrimaryColor = color;
    }

    stats.mode = visualizerSettings.getMode();

    // ===== DRAW =====
    this.activePreset?.draw(this.ctx, this.canvas, this.analyser, this.dataArray, stats);
  };

  async switchPreset(key: string) {
    await this.ensurePreset(key);
    this.setPreset(key);
  }

  setPreset(key: string) {
    if (!this.presets || !this.presets[key]) return;

    const prevPreset = this.activePreset;
    const nextPreset = this.presets[key];
    const shouldForceClone =
      !!prevPreset && prevPreset !== nextPreset && (!!prevPreset.managesOwnContext || !!nextPreset.managesOwnContext);

    if (prevPreset === nextPreset && (this.ctx || prevPreset?.isInitialized)) {
      return;
    }

    if (prevPreset?.destroy) {
      prevPreset.destroy();
    }

    this._currentContextType = undefined;
    this.ctx = null;

    this.activePresetKey = key;
    this.initContext(shouldForceClone);
    this.resize();
    this.canvas.style.display = this.isActive ? 'block' : 'none';

    if (nextPreset.lazyInit && this.audioContext) {
      const sourceNode = audioContextManager.getSourceNode();
      void nextPreset.lazyInit(this.canvas, this.audioContext, sourceNode).then(() => {
        if (this.activePreset === nextPreset) {
          this.resize();
        }
      });
    }
  }

  destroy() {
    this.stop();
    document.removeEventListener('visibilitychange', this._visibilityBound);
    if (this.activePreset?.destroy) {
      this.activePreset.destroy();
    }
    this.ctx = null;
    this._currentContextType = undefined;
    this._currentManagesOwnContext = false;
  }

  applyPresetOverride(key: string) {
    if (!this.presets?.[key] || this.activePresetKey === key) return;

    if (this.activePreset?.destroy) {
      this.activePreset.destroy();
    }

    this._currentContextType = undefined;
    this.ctx = null;
    this.activePresetKey = key;
  }
}
