const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('electronAPI', {
    pickFolders: () => ipcRenderer.invoke('folders:pick'),
    registerFolder: (dirPath) => ipcRenderer.invoke('folders:register', dirPath),
    unregisterFolder: (dirPath) => ipcRenderer.invoke('folders:unregister', dirPath),
    scanFolder: (dirPath) => ipcRenderer.invoke('folders:scan', dirPath),
    readBytes: (filePath) => ipcRenderer.invoke('fs:readBytes', filePath),
    readText: (filePath) => ipcRenderer.invoke('fs:readText', filePath),
    writeText: (filePath, content) => ipcRenderer.invoke('fs:writeText', filePath, content),
    deleteFile: (filePath) => ipcRenderer.invoke('fs:deleteFile', filePath),
    getMediaUrl: (filePath) => `local-media://file/?p=${encodeURIComponent(filePath)}`,
    updatePlayerState: (state) => ipcRenderer.send('player:state', state),
    onPlayerCommand: (callback) => {
        const listener = (_event, cmd) => callback(cmd);
        ipcRenderer.on('player:command', listener);
        return () => ipcRenderer.removeListener('player:command', listener);
    },
    onFolderChanged: (callback) => {
        const listener = (_event, dirPath) => callback(dirPath);
        ipcRenderer.on('folders:changed', listener);
        return () => ipcRenderer.removeListener('folders:changed', listener);
    },
});
