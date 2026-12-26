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
    butterchurnPresets?: { getPresets?: () => Record<string, unknown> };
}
