/* Smart Source Picker: monitors, visible DWM windows, live thumbnails, and optional Region crop. */
import { tx } from '../../../i18n/core.js';
import { useState } from 'react';
import { Button, Card, Check, Empty, StatusBadge } from '../../../components/ui.jsx';
import { I, Icon } from '../../../shell/Icon.jsx';
import RegionPicker from '../screen/Region.jsx';
import { regionToPixels, targetKey, targetOf, thumbnailUrl } from './captureUtils.js';

function SourceThumb({ target, rev, label }) {
  // Failed state is keyed to the exact URL: a refresh (rev bump) changes src and reloads the thumbnail.
  const [failedSrc, setFailedSrc] = useState(null);
  const src = thumbnailUrl(target, 320, rev);
  const failed = failedSrc === src;
  return (
    <div className="cap-thumb-box">
      {!failed && src
        ? <img src={src} alt={label} loading="lazy" onError={() => setFailedSrc(src)} />
        : <Icon d={target.kind === 'window' ? I.window : I.monitor} size={24} />}
    </div>
  );
}

export default function SourcePicker({
  sources,
  loading,
  rev,
  selected,
  selectedItem,
  region,
  opts,
  disabled,
  onSelect,
  onRegionChange,
  onOptsChange,
  onRefresh,
}) {
  const [kindTab, setKindTab] = useState('monitor');
  const monitors = sources?.monitors || [];
  const windows = sources?.windows || [];
  const items = kindTab === 'window' ? windows : monitors;
  const activeKey = targetKey(selected);
  const pixelRegion = regionToPixels(region, selectedItem);

  const regions = region
    ? [{ id: 'cap-crop', on: true, x: region.x, y: region.y, w: region.w, h: region.h }]
    : [];

  return (
    <Card title={tx('CAP_SOURCE_TITLE')} id="cap-sources">
      <div className="cap-head">
        <div className="seg cap-tabs" role="tablist" aria-label={tx('CAP_SOURCE_TITLE')}>
          <button
            type="button"
            role="tab"
            id="cap-tab-monitors"
            aria-selected={kindTab === 'monitor'}
            className={kindTab === 'monitor' ? 'on' : ''}
            onClick={() => setKindTab('monitor')}
          >
            <Icon d={I.monitor} size={15} /> {tx('CAP_MONITORS')} ({monitors.length})
          </button>
          <button
            type="button"
            role="tab"
            id="cap-tab-windows"
            aria-selected={kindTab === 'window'}
            className={kindTab === 'window' ? 'on' : ''}
            onClick={() => setKindTab('window')}
          >
            <Icon d={I.window} size={15} /> {tx('CAP_WINDOWS')} ({windows.length})
          </button>
        </div>
        <Button size="sm" icon={I.refresh} busy={loading} onClick={onRefresh} id="cap-refresh">
          {tx('CAP_REFRESH')}
        </Button>
      </div>

      {items.length === 0 ? (
        <Empty>{loading ? tx('CAP_LOADING_SOURCES') : tx('CAP_NO_SOURCES')}</Empty>
      ) : (
        <div className="cap-sources" role="list">
          {items.map(item => {
            const tgt = targetOf(kindTab, item);
            const key = targetKey(tgt);
            const isSelected = key === activeKey;
            const title = kindTab === 'window' ? item.title : item.name;
            const sub = kindTab === 'window'
              ? `${item.processName || 'app'} · ${item.width}×${item.height}`
              : `${item.width}×${item.height} · ${item.refreshRate || 60} Hz`;
            return (
              <button
                type="button"
                key={key}
                role="listitem"
                aria-pressed={isSelected}
                disabled={disabled}
                className={'cap-source' + (isSelected ? ' on' : '')}
                onClick={() => onSelect(tgt, item)}
              >
                <SourceThumb target={tgt} rev={rev} label={title} />
                <div className="cap-source-meta">
                  <span className="cap-source-title" title={title} translate="no">{title}</span>
                  <span className="cap-source-sub">{sub}</span>
                  {kindTab === 'monitor' && item.primary && (
                    <StatusBadge tone="ok">{tx('CAP_PRIMARY')}</StatusBadge>
                  )}
                  {kindTab === 'window' && item.minimized && (
                    <StatusBadge tone="warn">{tx('CAP_MINIMIZED')}</StatusBadge>
                  )}
                </div>
              </button>
            );
          })}
        </div>
      )}

      {selected && selectedItem && (
        <div className="cap-stage-wrap">
          <div className="cap-stage-bar">
            <span className="hint">
              {pixelRegion
                ? tx('CAP_REGION_ACTIVE', pixelRegion.x, pixelRegion.y, pixelRegion.width, pixelRegion.height)
                : tx('CAP_REGION_HINT')}
            </span>
            {region && (
              <Button size="sm" icon={I.crop} disabled={disabled} onClick={() => onRegionChange(null)} id="cap-region-clear">
                {tx('CAP_REGION_CLEAR')}
              </Button>
            )}
          </div>
          <RegionPicker regions={regions} onAdd={drawn => !disabled && onRegionChange(drawn)}>
            <img
              className="cap-stage-img"
              src={thumbnailUrl(selected, 720, rev)}
              alt={selectedItem.title || selectedItem.name}
            />
          </RegionPicker>
        </div>
      )}

      <div className="checks" style={{ marginTop: 14 }}>
        <Check id="cap-cursor" checked={opts.cursor} disabled={disabled} onChange={v => onOptsChange({ cursor: v })}>
          {tx('CAP_OPT_CURSOR')}
        </Check>
        <Check id="cap-border" checked={opts.border} disabled={disabled} onChange={v => onOptsChange({ border: v })}>
          {tx('CAP_OPT_BORDER')}
        </Check>
        <Check id="cap-cursor-log" checked={opts.recordCursorLog} disabled={disabled} onChange={v => onOptsChange({ recordCursorLog: v })}>
          {tx('CAP_OPT_CURSOR_LOG')}
        </Check>
      </div>
    </Card>
  );
}
