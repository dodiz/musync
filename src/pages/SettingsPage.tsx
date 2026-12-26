import * as React from 'react';
import { useState } from 'react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { Input } from '@/ui/input.tsx';
import { Select } from '@/ui/select.tsx';
import { Switch } from '@/ui/switch.tsx';
import { db } from '@/lib/db.ts';
import { audioContextManager, getPresetsForBandCount } from '@/lib/audio-context.ts';
import { showNotification } from '@/lib/notifications.ts';
import { downloadJsonFile } from '@/lib/utils.ts';
import {
    binauralDspSettings,
    disableBlurEffectsSettings,
    dynamicColorSettings,
    equalizerSettings,
    exponentialVolumeSettings,
    fontSettings,
    monoAudioSettings,
    replayGainSettings,
    themeManager,
    waveformSettings,
} from '@/lib/storage.ts';

function SettingsGroup({ title, children }: { title: string; children: React.ReactNode }) {
    return (
        <div className="mb-5 flex flex-col gap-3 rounded-[var(--radius)] border border-[var(--border)] bg-[var(--card)] p-4">
            <h3 className="m-0 border-b border-[var(--border)] pb-2.5 text-[15px] font-semibold text-[var(--fg)]">
                {title}
            </h3>
            {children}
        </div>
    );
}

function SettingRow({
    title,
    description,
    children,
}: {
    title: string;
    description: string;
    children: React.ReactNode;
}) {
    return (
        <div className="flex flex-wrap items-center justify-between gap-4 py-1">
            <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                <strong className="text-[13px] font-medium text-[var(--fg)]">{title}</strong>
                <span className="text-xs text-[var(--muted)]">{description}</span>
            </div>
            <div className="shrink-0">{children}</div>
        </div>
    );
}

export function SettingsPage() {
    const { player, settingsVersion, bumpSettingsVersion, triggerImportBackup, triggerImportAutoEq } = useApp();
    void settingsVersion;

    const bandCount = equalizerSettings.getBandCount();
    const freqs = audioContextManager.frequencies || [];
    const presets = getPresetsForBandCount(bandCount);

    const [theme, setTheme] = useState(() => themeManager.getTheme());
    const [font, setFont] = useState(() => fontSettings.getFont());
    const [dynamicColor, setDynamicColor] = useState(() => dynamicColorSettings.isEnabled());
    const [disableBlur, setDisableBlur] = useState(() => disableBlurEffectsSettings.isEnabled());
    const [rgMode, setRgMode] = useState(() => replayGainSettings.getMode());
    const [rgPreamp, setRgPreamp] = useState(() => String(replayGainSettings.getPreamp()));
    const [speed, setSpeed] = useState(() => String(player?.speed ?? 1));
    const [expVol, setExpVol] = useState(() => exponentialVolumeSettings.isEnabled());
    const [mono, setMono] = useState(() => monoAudioSettings.isEnabled());
    const [waveform, setWaveform] = useState(() => waveformSettings.isEnabled());
    const [eqEnabled, setEqEnabled] = useState(() => equalizerSettings.isEnabled());
    const [eqPreset, setEqPreset] = useState(() => equalizerSettings.getPreset());
    const [gains, setGains] = useState<number[]>(() => equalizerSettings.getGains(bandCount));
    const [binauralEnabled, setBinauralEnabled] = useState(() => binauralDspSettings.isEnabled());
    const [crossfeed, setCrossfeed] = useState(() => binauralDspSettings.getCrossfeedEnabled());

    const presetOptions = [
        { value: 'flat', label: 'Flat' },
        ...Object.entries(presets)
            .filter(([k]) => k !== 'flat')
            .map(([k, p]) => ({ value: k, label: p?.name || k })),
    ];

    return (
        <div>
            <div className="mb-6">
                <h1 className="m-0 text-[28px] font-bold tracking-[-0.025em]">Settings</h1>
                <p className="m-0 mt-1 text-[13px] text-[var(--muted)]">All preferences stay in local storage</p>
            </div>

            <SettingsGroup title="Appearance">
                <SettingRow title="Theme" description="Color scheme for the player">
                    <Select
                        value={theme}
                        onValueChange={(v) => {
                            setTheme(v);
                            themeManager.setTheme(v);
                        }}
                        options={themeManager.THEMES.map((t) => ({ value: t, label: t[0].toUpperCase() + t.slice(1) }))}
                    />
                </SettingRow>
                <SettingRow title="Font" description="Bundled local & system fonts only">
                    <Select
                        value={font}
                        onValueChange={(v) => {
                            setFont(v);
                            fontSettings.setFont(v);
                        }}
                        options={fontSettings.FONTS.map((f) => ({ value: f.id, label: f.label }))}
                    />
                </SettingRow>
                <SettingRow title="Dynamic Accent Color" description="Extract accent color from cover art">
                    <Switch
                        checked={dynamicColor}
                        onCheckedChange={(v) => {
                            setDynamicColor(v);
                            dynamicColorSettings.setEnabled(v);
                        }}
                    />
                </SettingRow>
                <SettingRow title="Disable Blur Effects" description="Improves performance on older devices">
                    <Switch
                        checked={disableBlur}
                        onCheckedChange={(v) => {
                            setDisableBlur(v);
                            disableBlurEffectsSettings.setEnabled(v);
                        }}
                    />
                </SettingRow>
            </SettingsGroup>

            <SettingsGroup title="Audio & Playback">
                <SettingRow title="ReplayGain" description="Normalize loudness using embedded tags">
                    <Select
                        value={rgMode}
                        onValueChange={(v) => {
                            setRgMode(v);
                            replayGainSettings.setMode(v);
                            player?.applyVolume();
                        }}
                        options={['off', 'track', 'album'].map((m) => ({
                            value: m,
                            label: m[0].toUpperCase() + m.slice(1),
                        }))}
                    />
                </SettingRow>
                <SettingRow title="ReplayGain Preamp (dB)" description="Adjustment before limiting">
                    <Input
                        type="number"
                        className="w-24"
                        min={-15}
                        max={15}
                        step={0.5}
                        value={rgPreamp}
                        onChange={(e) => {
                            setRgPreamp(e.target.value);
                            replayGainSettings.setPreamp(parseFloat(e.target.value));
                            player?.applyVolume();
                        }}
                    />
                </SettingRow>
                <SettingRow title="Playback Speed" description="0.25x to 3.0x">
                    <Input
                        type="number"
                        className="w-24"
                        min={0.25}
                        max={3}
                        step={0.05}
                        value={speed}
                        onChange={(e) => {
                            setSpeed(e.target.value);
                            player?.setSpeed(parseFloat(e.target.value));
                        }}
                    />
                </SettingRow>
                <SettingRow title="Exponential Volume" description="More natural volume curve">
                    <Switch
                        checked={expVol}
                        onCheckedChange={(v) => {
                            setExpVol(v);
                            exponentialVolumeSettings.setEnabled(v);
                            player?.applyVolume();
                        }}
                    />
                </SettingRow>
                <SettingRow title="Mono Audio" description="Sum stereo channels to mono">
                    <Switch
                        checked={mono}
                        onCheckedChange={(v) => {
                            setMono(v);
                            audioContextManager.toggleMonoAudio(v);
                        }}
                    />
                </SettingRow>
                <SettingRow title="Waveform Bar" description="Decode local audio peaks in the seek bar">
                    <Switch
                        checked={waveform}
                        onCheckedChange={(v) => {
                            setWaveform(v);
                            waveformSettings.setEnabled(v);
                        }}
                    />
                </SettingRow>
                <SettingRow title="Sleep Timer" description="Pause playback automatically">
                    <div className="flex gap-1.5">
                        {[15, 30, 60].map((min) => (
                            <Button key={min} variant="secondary" size="sm" onClick={() => player?.setSleepTimer(min)}>
                                {min}m
                            </Button>
                        ))}
                        <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => {
                                player?.clearSleepTimer();
                                showNotification('Sleep timer cancelled');
                            }}
                        >
                            Off
                        </Button>
                    </div>
                </SettingRow>
            </SettingsGroup>

            <SettingsGroup title="Equalizer & AutoEq">
                <SettingRow title="Enable EQ" description={`${bandCount}-band parametric equalizer`}>
                    <Switch
                        checked={eqEnabled}
                        onCheckedChange={(v) => {
                            setEqEnabled(v);
                            audioContextManager.toggleEQ(v);
                        }}
                    />
                </SettingRow>
                <SettingRow title="Preset" description="Apply a built-in EQ curve">
                    <Select
                        value={eqPreset}
                        onValueChange={(v) => {
                            setEqPreset(v);
                            audioContextManager.applyPreset(v);
                            setGains(equalizerSettings.getGains(bandCount));
                            bumpSettingsVersion();
                        }}
                        options={presetOptions}
                    />
                </SettingRow>
                <SettingRow title="Import Local AutoEq File" description="Load a .txt / .csv headphone measurement">
                    <Button variant="secondary" size="sm" onClick={triggerImportAutoEq}>
                        Import File
                    </Button>
                </SettingRow>
                <div className="mt-2 grid grid-cols-[repeat(auto-fit,minmax(36px,1fr))] gap-2 overflow-x-auto pb-1">
                    {gains.map((g, i) => {
                        const hz = freqs[i] || 0;
                        const label = hz >= 1000 ? `${(hz / 1000).toFixed(1)}k` : `${hz || i + 1}`;
                        return (
                            <div key={i} className="flex flex-col items-center gap-1.5">
                                <input
                                    type="range"
                                    min={-12}
                                    max={12}
                                    step={0.5}
                                    value={g}
                                    aria-label={`Band ${label}`}
                                    onChange={(e) => {
                                        const val = parseFloat(e.target.value);
                                        audioContextManager.setBandGain(i, val);
                                        setGains((prev) => prev.map((x, idx) => (idx === i ? val : x)));
                                    }}
                                    className="eq-vertical h-28 cursor-pointer"
                                />
                                <span className="text-[10px] text-[var(--muted)] tabular-nums">{label}</span>
                            </div>
                        );
                    })}
                </div>
            </SettingsGroup>

            <SettingsGroup title="Binaural DSP">
                <SettingRow title="Enable Binaural / Crossfeed" description="Headphone spatial processing">
                    <Switch
                        checked={binauralEnabled}
                        onCheckedChange={(v) => {
                            setBinauralEnabled(v);
                            void audioContextManager.toggleBinaural(v);
                        }}
                    />
                </SettingRow>
                <SettingRow title="Crossfeed" description="Subtle left-right blending for headphones">
                    <Switch
                        checked={crossfeed}
                        onCheckedChange={(v) => {
                            setCrossfeed(v);
                            void audioContextManager.setBinauralCrossfeedEnabled(v);
                        }}
                    />
                </SettingRow>
            </SettingsGroup>

            <SettingsGroup title="Backup & Data">
                <SettingRow
                    title="Export / Import Backup"
                    description="Saves likes, playlists, history, and settings as JSON"
                >
                    <div className="flex gap-2">
                        <Button
                            variant="secondary"
                            size="sm"
                            onClick={async () => {
                                const data = await db.exportData();
                                downloadJsonFile(`musync-backup-${new Date().toISOString().slice(0, 10)}.json`, data);
                                showNotification('Backup exported');
                            }}
                        >
                            Export JSON
                        </Button>
                        <Button variant="secondary" size="sm" onClick={triggerImportBackup}>
                            Import JSON
                        </Button>
                    </div>
                </SettingRow>
                <SettingRow
                    title="Reset All Local Data"
                    description="Clears saved folders, playlists, likes, history, and settings"
                >
                    <Button
                        variant="danger"
                        size="sm"
                        onClick={async () => {
                            if (!window.confirm('Reset all local folders, playlists, likes, history, and settings?'))
                                return;
                            await db.clearAllData();
                            localStorage.clear();
                            window.location.reload();
                        }}
                    >
                        Reset Everything
                    </Button>
                </SettingRow>
            </SettingsGroup>
        </div>
    );
}
