interface ElectronAPI {
    pickFolders: () => Promise<Array<{ path: string; name: string }>>;
    registerFolder: (dirPath: string) => Promise<boolean>;
    unregisterFolder: (dirPath: string) => Promise<boolean>;
    scanFolder: (dirPath: string) => Promise<
        Array<{
            path: string;
            name: string;
            relativePath: string;
            dir: string;
            size: number;
            lastModified: number;
        }>
    >;
    readBytes: (filePath: string) => Promise<Uint8Array>;
    readText: (filePath: string) => Promise<string>;
    writeText: (filePath: string, content: string) => Promise<boolean>;
    deleteFile: (filePath: string) => Promise<boolean>;
    getMediaUrl: (filePath: string) => string;
    updatePlayerState: (state: { title: string; artist: string; playing: boolean }) => void;
    onPlayerCommand: (callback: (cmd: 'toggle' | 'prev' | 'next') => void) => () => void;
    onFolderChanged: (callback: (dirPath: string) => void) => () => void;
}

interface Window {
    electronAPI: ElectronAPI;
    butterchurnPresets?: { getPresets?: () => Record<string, any> };
    webkitAudioContext?: typeof AudioContext;
}

declare module '*.svg?svg&icon' {
    const iconFn: (size?: number, attrs?: Record<string, string>) => string;
    export default iconFn;
}

declare module '*.svg?svg&icon&class=heart-icon' {
    const iconFn: (size?: number, attrs?: Record<string, string>) => string;
    export default iconFn;
}

declare module '*.svg?svg&icon&class=heart-icon+filled' {
    const iconFn: (size?: number, attrs?: Record<string, string>) => string;
    export default iconFn;
}

declare module 'butterchurn' {
    const butterchurn: {
        createVisualizer: (ctx: AudioContext, canvas: HTMLCanvasElement, opts: Record<string, any>) => any;
    };
    export default butterchurn;
}

declare module 'butterchurn-presets' {
    const presets: any;
    export default presets;
}

declare module '@kawarp/core' {
    export const Kawarp: any;
    export default Kawarp;
}
