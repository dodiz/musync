export class LCDPreset {
  name: string;
  gridCols: number;
  maxVol: number;
  volDecay: number;
  prevData: Float32Array;
  peakData: Float32Array;
  primaryColor: string;
  disableShake: boolean;
  _gridPattern: CanvasPattern | null;
  _gridPatternCtx: CanvasRenderingContext2D | null;
  _colorCacheKey: string;
  _barColors: string[];

  constructor() {
    this.name = 'LCD Pixels';
    this.gridCols = 48;

    // Auto-gain tracking
    this.maxVol = 60;
    this.volDecay = 0.995;

    // Smoothing state
    this.prevData = new Float32Array(this.gridCols).fill(0);
    this.peakData = new Float32Array(this.gridCols).fill(0);

    this.primaryColor = '#ffffff';
    this.disableShake = false;

    // Cached 2D dot-matrix pattern (replaces costly full-screen WebGL overlay)
    this._gridPattern = null;
    this._gridPatternCtx = null;

    // Cached per-column colors
    this._colorCacheKey = '';
    this._barColors = [];
  }

  _ensureGridPattern(ctx: CanvasRenderingContext2D) {
    if (this._gridPattern && this._gridPatternCtx === ctx) return this._gridPattern;

    const tile = document.createElement('canvas');
    tile.width = 6;
    tile.height = 6;
    const tctx = tile.getContext('2d');
    if (!tctx) return null;

    // Subtle dark pixel mask creating the LCD dot-matrix texture
    tctx.fillStyle = 'rgba(0, 0, 0, 0.32)';
    tctx.fillRect(0, 0, 6, 6);
    tctx.clearRect(1, 1, 4, 4);

    this._gridPattern = ctx.createPattern(tile, 'repeat');
    this._gridPatternCtx = ctx;
    return this._gridPattern;
  }

  _ensureBarColors(primaryColor: string) {
    if (this._colorCacheKey === primaryColor && this._barColors.length === this.gridCols) {
      return;
    }
    this._colorCacheKey = primaryColor;
    this._barColors = Array.from({ length: this.gridCols }, (_, c) => {
      const variation = 0.75 + Math.abs(Math.sin(c * 127.1)) * 0.25;
      return this.adjustBrightness(primaryColor, variation);
    });
  }

  resize() {}

  draw(
    ctx: CanvasRenderingContext2D,
    canvas: HTMLCanvasElement,
    analyser: AnalyserNode | null,
    dataArray: Uint8Array,
    params: Record<string, any>
  ) {
    const { width, height } = canvas;
    if (width === 0 || height === 0) return;

    const { kick, primaryColor, mode } = params;
    const safeColor = primaryColor || '#fafafa';

    this.primaryColor = safeColor;
    this._ensureBarColors(safeColor);

    canvas.style.mixBlendMode = 'normal';
    canvas.style.opacity = '1';

    const isDark = document.documentElement.getAttribute('data-theme') !== 'white';

    // --- Background ---
    ctx.clearRect(0, 0, width, height);
    if (mode !== 'blended') {
      ctx.fillStyle = isDark ? '#050505' : '#e6e6e6';
      ctx.fillRect(0, 0, width, height);
    }

    // --- Audio Data Processing ---
    const data = this.processAudio(dataArray, analyser);

    // --- Perspective Constants ---
    const centerX = width / 2;
    const centerY = height * 0.35;
    const startX = width * 0.05;
    const endX = width * 0.95;
    const totalW = endX - startX;
    const maxBarH = height;
    const startScale = 2.0; // Left (near)
    const endScale = 0.05; // Right (far)
    const scaleDelta = endScale - startScale;
    const totalIntegral = startScale + 0.5 * scaleDelta;

    // --- Apply Global Skew Transform ---
    ctx.save();
    ctx.translate(centerX, centerY);
    ctx.transform(1, -0.08, 0.2, 1, 0, 0);
    ctx.translate(-centerX, -centerY);

    // Shake on kick
    if (!this.disableShake && kick > 0.1) {
      const shake = kick * 8;
      ctx.translate((Math.random() - 0.5) * 2 * shake, (Math.random() - 0.5) * shake);
    }

    // --- Draw Bars with lightweight layered glow (no expensive shadowBlur) ---
    const baseBarW = (totalW / this.gridCols) * 0.7;

    for (let c = 0; c < this.gridCols; c++) {
      const normVal = data[c];
      if (normVal < 0.01) continue;

      const p = c / (this.gridCols - 1);
      const scale = startScale + scaleDelta * p;
      const pIntegral = startScale * p + 0.5 * scaleDelta * p * p;
      const pPerspective = pIntegral / totalIntegral;
      const cx = startX + pPerspective * totalW;
      const barW = baseBarW * scale;
      const h = normVal * maxBarH * scale;
      if (h < 1) continue;

      const barColor = this._barColors[c];

      // Outer glow
      ctx.fillStyle = safeColor;
      ctx.globalAlpha = 0.08 + normVal * 0.08;
      this.drawCapsule(ctx, cx, centerY, barW * 2.2, h + barW * 1.1);

      // Inner glow
      ctx.globalAlpha = 0.16 + normVal * 0.12;
      this.drawCapsule(ctx, cx, centerY, barW * 1.45, h + barW * 0.45);

      // Crisp core capsule
      ctx.globalAlpha = 1;
      ctx.fillStyle = barColor;
      this.drawCapsule(ctx, cx, centerY, barW, h);
    }

    ctx.restore();

    // --- Cached dot-matrix overlay ---
    const pattern = this._ensureGridPattern(ctx);
    if (pattern) {
      ctx.save();
      ctx.globalAlpha = isDark ? 0.85 : 0.45;
      ctx.fillStyle = pattern;
      ctx.fillRect(0, 0, width, height);
      ctx.restore();
    }
  }

  // Process audio with responsive dynamics
  processAudio(dataArray: Uint8Array, analyser: AnalyserNode | null) {
    const result = new Float32Array(this.gridCols);
    const center = Math.floor(this.gridCols / 2);
    const totalBins = dataArray.length;
    if (totalBins === 0) return result;

    let peakVal = 0;

    // Sample rate and bin size
    const sampleRate = analyser?.context?.sampleRate || 48000;
    const binSize = sampleRate / (totalBins * 2);

    const minFreq = 40;
    const maxFreq = 22000;

    for (let i = 0; i < center; i++) {
      const p = i / (center - 1);
      const pNext = (i + 1) / (center - 1);

      const targetStartFreq = minFreq * Math.pow(maxFreq / minFreq, p);
      const targetEndFreq = minFreq * Math.pow(maxFreq / minFreq, pNext);

      const startBin = Math.max(1, Math.floor(targetStartFreq / binSize));
      const endBin = Math.max(startBin + 1, Math.floor(targetEndFreq / binSize));

      let sum = 0;
      let count = 0;
      for (let k = startBin; k < endBin && k < totalBins; k++) {
        sum += dataArray[k];
        count++;
      }
      let val = count > 0 ? sum / count : startBin < totalBins ? dataArray[startBin] : 0;

      // Pink noise compensation (boost highs)
      val *= 1 + p * 1.8;
      if (val > peakVal) peakVal = val;

      const leftIdx = center - 1 - i;
      const rightIdx = center + i;

      const rise = 0.28;
      const fall = 0.1;

      for (const idx of [leftIdx, rightIdx]) {
        const prev = this.prevData[idx];
        this.prevData[idx] = prev + (val - prev) * (val > prev ? rise : fall);
      }
    }

    // Responsive auto-gain so quiet intros still animate immediately
    this.maxVol = Math.max(this.maxVol * this.volDecay, peakVal, 30);
    const normFactor = 230 / this.maxVol;

    for (let c = 0; c < this.gridCols; c++) {
      let v = (this.prevData[c] * normFactor) / 255;

      const gate = 0.15;
      if (v < gate) v = 0;
      else v = (v - gate) / (1 - gate);

      v = Math.pow(Math.min(1, v), 1.5);
      result[c] = v;
    }

    return result;
  }

  // Draw rounded capsule shape
  drawCapsule(ctx: CanvasRenderingContext2D, cx: number, cy: number, w: number, h: number) {
    if (h < w) {
      ctx.beginPath();
      ctx.arc(cx, cy, Math.max(0.5, h / 2), 0, Math.PI * 2);
      ctx.fill();
      return;
    }
    const halfH = h / 2;
    const r = w / 2;
    ctx.beginPath();
    ctx.arc(cx, cy - halfH + r, r, Math.PI, 0);
    ctx.lineTo(cx + r, cy + halfH - r);
    ctx.arc(cx, cy + halfH - r, r, 0, Math.PI);
    ctx.lineTo(cx - r, cy - halfH + r);
    ctx.closePath();
    ctx.fill();
  }

  // Adjust hex color brightness (supports #rgb and #rrggbb)
  adjustBrightness(hex: string, factor: number) {
    let normalized = hex.trim();
    if (/^#[0-9a-f]{3}$/i.test(normalized)) {
      normalized = `#${normalized[1]}${normalized[1]}${normalized[2]}${normalized[2]}${normalized[3]}${normalized[3]}`;
    }
    if (!/^#[0-9a-f]{6}$/i.test(normalized)) {
      return hex;
    }
    const r = parseInt(normalized.slice(1, 3), 16);
    const g = parseInt(normalized.slice(3, 5), 16);
    const b = parseInt(normalized.slice(5, 7), 16);
    const clamp = (v: number) => Math.min(255, Math.max(0, Math.round(v * factor)));
    return `rgb(${clamp(r)},${clamp(g)},${clamp(b)})`;
  }

  destroy() {
    this._gridPattern = null;
    this._gridPatternCtx = null;
    this._colorCacheKey = '';
    this._barColors = [];
    this.prevData.fill(0);
    this.peakData.fill(0);
    this.maxVol = 60;
  }
}
