import { describe, test, expect, beforeEach } from 'bun:test';
import {
    themeManager,
    fontSettings,
    exponentialVolumeSettings,
    crossfadeSettings,
    equalizerSettings,
} from '../storage.ts';

describe('storage.js', () => {
    beforeEach(() => {
        localStorage.clear();
    });

    test('themeManager persists and resolves themes', () => {
        expect(themeManager.getTheme()).toBe('dark');
        themeManager.setTheme('oled');
        expect(themeManager.getTheme()).toBe('oled');
        expect(document.documentElement.getAttribute('data-theme')).toBe('oled');
    });

    test('fontSettings uses bundled/system fonts only', () => {
        expect(fontSettings.FONTS.every((f) => !/https?:\/\//i.test(f.family))).toBe(true);
        fontSettings.setFont('monospace');
        expect(fontSettings.getFont()).toBe('monospace');
    });

    test('exponentialVolumeSettings applies and inverts curve', () => {
        exponentialVolumeSettings.setEnabled(true);
        expect(exponentialVolumeSettings.applyCurve(0.5)).toBeCloseTo(0.125);
        expect(exponentialVolumeSettings.inverseCurve(0.125)).toBeCloseTo(0.5);
        exponentialVolumeSettings.setEnabled(false);
        expect(exponentialVolumeSettings.applyCurve(0.5)).toBe(0.5);
    });

    test('crossfadeSettings clamps duration', () => {
        crossfadeSettings.setDuration(30);
        expect(crossfadeSettings.getDuration()).toBe(12);
        crossfadeSettings.setDuration(0);
        expect(crossfadeSettings.getDuration()).toBe(1);
    });

    test('equalizerSettings interpolates gains across band counts', () => {
        const res = equalizerSettings.interpolateGains([0, 6], 3);
        expect(res).toEqual([0, 3, 6]);
    });
});
