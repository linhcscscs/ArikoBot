// The one thing the page may ask of the desktop window: draw translations over the screen.
const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('vtOverlay', {
  show: (boxes, style) => ipcRenderer.send('vt-overlay', boxes, style),
  hide: () => ipcRenderer.send('vt-overlay', null),
  onToggle: listener => {
    const handler = (_, visible) => listener(visible);
    ipcRenderer.on('vt-overlay-visible', handler);
    return () => ipcRenderer.removeListener('vt-overlay-visible', handler);
  },
});

contextBridge.exposeInMainWorld('vtDesktop', { hideForNative: () => ipcRenderer.send('vt-native') });
