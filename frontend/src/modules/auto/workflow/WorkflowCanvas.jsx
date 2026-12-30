/* Draggable SVG-wired workflow canvas + zoom controls. */
import { tx } from '../../../i18n/core.js';
import { T, W, HEAD } from '../../../lib/workflow.js';
import { Button } from '../../../components/ui.jsx';
import WorkflowNode from './WorkflowNode.jsx';

const curve = (a, b) => { const dx = Math.max(50, Math.abs(b[0] - a[0]) / 2); return `M${a[0]},${a[1]} C${a[0] + dx},${a[1]} ${b[0] - dx},${b[1]} ${b[0]},${b[1]}`; };

export default function WorkflowCanvas({
  canvasRef, worldRef, g, zoom, wire, files, link, statusOf, targets,
  onStartPan, onDropNode, onRemoveEdge, onRemoveNode, onCopyNode, onWire, onMove, onKey,
  onLink, onFile, onConfig, onZoomBy, onResetZoom,
}) {
  const node = id => g.nodes.find(n => n.id === id);
  const port = (id, out, side = 0) => { const n = node(id); return [n.x + (out ? W : 0), n.y + HEAD / 2 + side * 30]; };

  return <>
    <div id="wf-canvas" ref={canvasRef} onPointerDown={onStartPan} onDragOver={e => e.preventDefault()} onDrop={onDropNode}>
      <div className="wf-sizer" style={{ width: 2600 * zoom, height: 1800 * zoom }}>
        <div id="wf-world" ref={worldRef} style={{ transform: `scale(${zoom})` }}>
          <svg id="wf-svg">
            {g.edges.map(([a, b, side = 0], i) => <g key={a + '-' + b + '-' + side}>
              <path d={curve(port(a, true, side), port(b, false))} className="wf-edge" />
              <path d={curve(port(a, true, side), port(b, false))} className="wf-hit" onClick={() => onRemoveEdge(i)}>
                <title>{tx('CLICK_TO_REMOVE_THE_CONNECTION')}</title>
              </path>
            </g>)}
            {wire && <path d={wire} className="wf-edge tmp" />}
          </svg>
          {g.nodes.map((n, i) => <WorkflowNode key={g.id + n.id} node={n} index={i + 1} fileName={files[n.id]?.name}
            status={statusOf(n.id)} linking={link?.id === n.id} onRemove={onRemoveNode} onCopy={onCopyNode}
            onWire={onWire} onMove={onMove} onKey={onKey} targets={T[n.type].outs ? targets(n) : []}
            onLink={onLink} onFile={f => onFile(n.id, f)} onConfig={(k, v) => onConfig(n.id, k, v)} />)}
        </div>
      </div>
    </div>
    <div className="wf-zoombar">
      <Button aria-label={tx('ZOOM_OUT')} onClick={() => onZoomBy(-0.1)}>−</Button>
      <Button id="wf-zoom" onClick={onResetZoom}>{Math.round(zoom * 100)}%</Button>
      <Button aria-label={tx('ZOOM_IN')} onClick={() => onZoomBy(0.1)}>+</Button>
    </div>
  </>;
}
