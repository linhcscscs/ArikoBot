/* Screen & Window Capture + Recorder page (docs/specs/capture-plan.md §1 & §5). */
import { tx } from '../../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApp } from '../../../state/AppContext.jsx';
import { api } from '../../../lib/api.js';
import { Button, ErrorBanner } from '../../../components/ui.jsx';
import { I } from '../../../shell/Icon.jsx';
import SourcePicker from './SourcePicker.jsx';
import RecorderControls from './RecorderControls.jsx';
import { buildScreenshotRequest, buildStartRequest, regionToPixels, targetKey } from './captureUtils.js';
import './capture.css';

const DEFAULT_OPTS = {
  cursor: true,
  border: false,
  recordCursorLog: false,
  format: 'png',
  fps: 30,
  audioSystem: true,
  audioApp: false,
  mic: '',
  name: '',
};

export default function CapturePage({ active }) {
  const { s, go, setVideoPatch, patchDraft } = useApp();
  const [sources, setSources] = useState(null);
  const [loading, setLoading] = useState(false);
  const [rev, setRev] = useState(0);
  const [selected, setSelected] = useState(null);
  const [selectedItem, setSelectedItem] = useState(null);
  const [region, setRegion] = useState(null);
  const [opts, setOpts] = useState(DEFAULT_OPTS);
  const [status, setStatus] = useState({ state: 'idle' });
  const [busy, setBusy] = useState('');
  const [error, setError] = useState('');
  const [lastShot, setLastShot] = useState(null);
  const [lastVideo, setLastVideo] = useState(null);
  const [copied, setCopied] = useState('');
  const mounted = useRef(true);
  const autoLoaded = useRef(false);

  const patchOpts = patch => setOpts(old => ({ ...old, ...patch }));

  const loadSources = useCallback(async () => {
    setLoading(true);
    setError('');
    try {
      const data = await api('/api/capture/sources');
      if (!mounted.current) return;
      setSources(data);
      setRev(r => r + 1);
      setSelected(prev => {
        const key = targetKey(prev);
        if (prev?.kind === 'window') {
          const hit = (data.windows || []).find(w => `window:${w.hwnd}` === key);
          if (hit) { setSelectedItem(hit); return prev; }
        } else if (prev?.kind === 'monitor') {
          const hit = (data.monitors || []).find(m => `monitor:${m.index}` === key);
          if (hit) { setSelectedItem(hit); return prev; }
        }
        const first = (data.monitors || []).find(m => m.primary) || data.monitors?.[0];
        if (first) {
          setSelectedItem(first);
          return { kind: 'monitor', index: first.index };
        }
        const firstWin = data.windows?.[0];
        if (firstWin) {
          setSelectedItem(firstWin);
          return { kind: 'window', hwnd: firstWin.hwnd };
        }
        setSelectedItem(null);
        return null;
      });
    } catch (e) {
      if (mounted.current) setError(e.message);
    } finally {
      if (mounted.current) setLoading(false);
    }
  }, []);

  const pollStatus = useCallback(async () => {
    try {
      const st = await api('/api/capture/status');
      if (mounted.current) setStatus(st || { state: 'idle' });
    } catch {
      /* ignore transient poll failures; user actions show errors */
    }
  }, []);

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  // Poll status only when the tab (re)activates; loadSources/pollStatus are stable refs,
  // so this never re-runs on loading/sources churn (no infinite retry loop on 503/400/500).
  useEffect(() => {
    if (!active) return;
    pollStatus();
    if (!autoLoaded.current) {
      autoLoaded.current = true;
      loadSources();
    }
  }, [active, loadSources, pollStatus]);

  const isRecording = status?.state === 'recording' || status?.state === 'paused';
  useEffect(() => {
    if (!active || !isRecording) return;
    const t = setInterval(pollStatus, 1000);
    return () => clearInterval(t);
  }, [active, isRecording, pollStatus]);

  const handleSelect = (tgt, item) => {
    setSelected(tgt);
    setSelectedItem(item);
    setRegion(null);
    if (tgt.kind !== 'window' && opts.audioApp) patchOpts({ audioApp: false });
  };

  const handleScreenshot = async () => {
    if (!selected || busy) return;
    setBusy('shot');
    setError('');
    try {
      const req = buildScreenshotRequest({
        target: selected,
        region: regionToPixels(region, selectedItem),
        cursor: opts.cursor,
        border: opts.border,
        format: opts.format,
        name: opts.name,
        exportDir: s.exp,
      });
      const res = await api('/api/capture/screenshot', { body: req });
      if (mounted.current) setLastShot(res);
    } catch (e) {
      if (mounted.current) setError(e.message);
    } finally {
      if (mounted.current) setBusy('');
    }
  };

  const handleStart = async () => {
    if (!selected || busy) return;
    setBusy('start');
    setError('');
    setLastVideo(null);
    try {
      const req = buildStartRequest({
        target: selected,
        region: regionToPixels(region, selectedItem),
        fps: opts.fps,
        audio: {
          system: opts.audioSystem && !opts.audioApp,
          appPid: opts.audioApp && selected.kind === 'window' ? selectedItem?.pid : undefined,
          mic: opts.mic || undefined,
        },
        cursor: opts.cursor,
        border: opts.border,
        recordCursorLog: opts.recordCursorLog,
        name: opts.name,
        exportDir: s.exp,
      });
      const st = await api('/api/capture/start', { body: req });
      if (mounted.current) setStatus(st || { state: 'recording' });
    } catch (e) {
      if (mounted.current) setError(e.message);
    } finally {
      if (mounted.current) setBusy('');
    }
  };

  const sendControl = async (cmd, path) => {
    if (busy) return;
    setBusy(cmd);
    setError('');
    try {
      const st = await api(path, { body: {} });
      if (!mounted.current) return;
      setStatus(st || { state: 'idle' });
      if (cmd === 'stop' && st?.out) setLastVideo(st);
    } catch (e) {
      if (mounted.current) setError(e.message);
    } finally {
      if (mounted.current) setBusy('');
    }
  };

  const copyPath = async path => {
    try {
      await navigator.clipboard.writeText(path);
      setCopied(path);
      setTimeout(() => mounted.current && setCopied(c => (c === path ? '' : c)), 2000);
    } catch {
      /* clipboard may be blocked in non-secure contexts */
    }
  };

  const sendVideo = out => {
    setVideoPatch({ srcMode: 'local', local: out });
    go('video');
  };

  const sendPost = out => {
    patchDraft({ postPath: out }); // draft.url belongs to the affiliate product link, not this file
    go('post');
  };

  return (
    <div id="capture-page">
      {status?.missing && (
        <div className="banner" role="alert" id="cap-missing">
          <span>{tx('CAP_MISSING_ENGINE')}</span>
          <Button size="sm" icon={I.settings} onClick={() => go('machine')}>{tx('CAP_OPEN_MACHINE')}</Button>
        </div>
      )}
      <ErrorBanner error={error} onRetry={loadSources} />
      <SourcePicker
        sources={sources}
        loading={loading}
        rev={rev}
        selected={selected}
        selectedItem={selectedItem}
        region={region}
        opts={opts}
        disabled={isRecording}
        onSelect={handleSelect}
        onRegionChange={setRegion}
        onOptsChange={patchOpts}
        onRefresh={loadSources}
      />
      <RecorderControls
        selected={selected}
        selectedItem={selectedItem}
        mics={sources?.mics || []}
        opts={opts}
        status={status}
        busy={busy}
        lastShot={lastShot}
        lastVideo={lastVideo}
        copied={copied}
        onOptsChange={patchOpts}
        onScreenshot={handleScreenshot}
        onStart={handleStart}
        onPause={() => sendControl('pause', '/api/capture/pause')}
        onResume={() => sendControl('resume', '/api/capture/resume')}
        onStop={() => sendControl('stop', '/api/capture/stop')}
        onCopy={copyPath}
        onSendVideo={sendVideo}
        onSendShorts={() => go('shorts')}
        onSendAnalyze={() => go('analyze')}
        onSendPost={sendPost}
        onSendComic={() => go('comic')}
        onSendThumb={() => go('thumbnail')}
      />
    </div>
  );
}
