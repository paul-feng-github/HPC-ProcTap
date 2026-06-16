import { useMemo, useState, useEffect } from 'react';

interface LifecycleEvent {
  id: number;
  timestamp: number;
  worker_id: string;
  rank: number;
  event_type: string;
  parent_pid: number;
  target_pid: number;
}

interface ProcessTimelineNode {
  pid: number;
  parent_pid: number;
  start: number;
  end: number;
  execs: number[];
  exited: boolean;
  children: ProcessTimelineNode[];
}

export function ProcessTimeline({ events }: { events: LifecycleEvent[] }) {
  const [now, setNow] = useState<number>(Date.now());

  useEffect(() => {
    const interval = setInterval(() => {
      setNow(Date.now());
    }, 100);
    return () => clearInterval(interval);
  }, []);

  const { minTime, maxTime, rootNodes } = useMemo(() => {
    if (events.length === 0) return { minTime: 0, maxTime: 1, rootNodes: [] };
    
    let minT = Infinity;
    let maxT = -Infinity;
    
    const procMap = new Map<number, ProcessTimelineNode>();
    
    events.forEach(e => {
      minT = Math.min(minT, e.timestamp);
      maxT = Math.max(maxT, e.timestamp);
      
      if (!procMap.has(e.target_pid)) {
        procMap.set(e.target_pid, {
          pid: e.target_pid,
          parent_pid: e.parent_pid || 0,
          start: e.timestamp,
          end: e.timestamp,
          execs: [],
          exited: false,
          children: []
        });
      }
      
      const p = procMap.get(e.target_pid)!;
      p.end = Math.max(p.end, e.timestamp);
      
      if (e.event_type === 'EXEC') {
        p.execs.push(e.timestamp);
      } else if (e.event_type === 'EXIT') {
        p.exited = true;
      }
    });
    
    // Some processes might still be running. Let's use `now` if it's larger than maxT.
    let effectiveMaxT = Math.max(maxT, now);

    // Build the tree
    const rootNodes: ProcessTimelineNode[] = [];
    
    procMap.forEach(p => {
      if (!p.exited && p.end < effectiveMaxT) {
        p.end = effectiveMaxT;
      }

      if (p.parent_pid === 0 || !procMap.has(p.parent_pid)) {
        rootNodes.push(p);
      } else {
        const parent = procMap.get(p.parent_pid)!;
        parent.children.push(p);
      }
    });
    
    // Sort roots by start time
    rootNodes.sort((a, b) => a.start - b.start);
    
    // Sort children by start time recursively
    const sortChildren = (node: ProcessTimelineNode) => {
      node.children.sort((a, b) => a.start - b.start);
      node.children.forEach(sortChildren);
    };
    rootNodes.forEach(sortChildren);
    
    // Ensure duration is non-zero
    if (effectiveMaxT === minT) effectiveMaxT = minT + 1;
    
    return { minTime: minT, maxTime: effectiveMaxT, rootNodes };
  }, [events, now]);

  const duration = maxTime - minTime;
  
  if (events.length === 0) return null;

  const renderNode = (node: ProcessTimelineNode, depth: number) => {
    // Prevent rendering overly deep trees
    if (depth > 10) return null;

    const leftPercent = ((node.start - minTime) / duration) * 100;
    const widthPercent = Math.max(((node.end - node.start) / duration) * 100, 0.5);
    
    const formatTime = (ms: number) => {
      const d = new Date(ms);
      return `${d.getHours().toString().padStart(2, '0')}:${d.getMinutes().toString().padStart(2, '0')}:${d.getSeconds().toString().padStart(2, '0')}.${d.getMilliseconds().toString().padStart(3, '0')}`;
    };
    const durationMs = node.end - node.start;
    
    return (
      <div key={node.pid} className="mb-1 w-full flex flex-col">
        <div className="flex items-center text-xs h-6 relative group w-full hover:bg-slate-700/50 rounded transition-colors">
          <div 
            className="w-32 shrink-0 tabular-nums flex items-center pr-2"
            style={{ paddingLeft: `${depth * 12 + 8}px` }}
          >
            <span className="text-slate-400 font-medium">PID {node.pid}</span>
          </div>
          <div className="flex-1 relative h-full">
            <div 
              className={`absolute h-[14px] top-[5px] rounded border shadow-sm transition-all duration-300 ${
                node.exited 
                  ? "bg-slate-600/80 border-slate-500" 
                  : "bg-blue-500/40 border-blue-400"
              }`}
              style={{ left: `${leftPercent}%`, width: `${widthPercent}%` }}
            >
              {/* Creation marker */}
              <div className="absolute left-0 w-[4px] h-full bg-green-400 rounded-l" />
              
              {/* Exit marker */}
              {node.exited && (
                <div className="absolute right-0 w-[4px] h-full bg-red-500 rounded-r" />
              )}

              {/* Exec markers */}
              {node.execs.map(ex => {
                const exLeft = ((ex - node.start) / Math.max(node.end - node.start, 1)) * 100;
                return (
                  <div 
                    key={ex} 
                    className="absolute w-2 h-2 bg-yellow-400 rounded-full top-1/2 -translate-y-1/2 -translate-x-1/2 z-10 shadow-[0_0_4px_rgba(250,204,21,0.8)]"
                    style={{ left: `${exLeft}%` }}
                  />
                );
              })}
            </div>
            
            {/* Custom Tooltip */}
            <div className="hidden group-hover:flex absolute left-1/2 -translate-x-1/2 bottom-full mb-1 z-50 w-64 bg-slate-900 border border-slate-600 shadow-2xl rounded-lg p-3 flex-col gap-1 text-[11px] text-slate-300 pointer-events-none">
              <div className="flex justify-between items-center mb-1">
                <span className="font-bold text-white text-sm">PID {node.pid}</span>
                <span className={`px-2 py-0.5 rounded text-[10px] font-bold ${node.exited ? 'bg-slate-700 text-slate-300' : 'bg-blue-500/20 text-blue-400 border border-blue-500/30'}`}>
                  {node.exited ? 'Exited' : 'Running'}
                </span>
              </div>
              <div className="flex justify-between border-b border-slate-700/50 pb-1">
                <span className="text-slate-500">Parent PID:</span>
                <span className="font-mono">{node.parent_pid === 0 ? 'N/A' : node.parent_pid}</span>
              </div>
              <div className="flex justify-between">
                <span className="text-slate-500">Created:</span>
                <span className="font-mono">{formatTime(node.start)}</span>
              </div>
              <div className="flex justify-between">
                <span className="text-slate-500">Exited:</span>
                <span className="font-mono">{node.exited ? formatTime(node.end) : '—'}</span>
              </div>
              <div className="flex justify-between">
                <span className="text-slate-500">Duration:</span>
                <span className="font-mono">{durationMs} ms</span>
              </div>
              {node.execs.length > 0 && (
                <div className="flex justify-between mt-1 pt-1 border-t border-slate-700/50">
                  <span className="text-slate-500">Exec Calls:</span>
                  <span className="font-mono text-yellow-400">{node.execs.length}</span>
                </div>
              )}
            </div>
          </div>
        </div>
        {node.children.length > 0 && (
          <div className="flex flex-col w-full relative">
            <div className="absolute left-0 top-0 bottom-0 w-px bg-slate-700/50" style={{ left: `${depth * 12 + 14}px` }} />
            {node.children.map(child => renderNode(child, depth + 1))}
          </div>
        )}
      </div>
    );
  };

  return (
    <div className="bg-slate-800/80 rounded-2xl border border-slate-700 p-4 mb-6 shadow-xl backdrop-blur-sm">
      <div className="flex justify-between items-center mb-4">
        <h3 className="text-sm font-semibold text-slate-200">Real-time Process Lifecycle</h3>
        <div className="flex gap-4 text-[10px] uppercase font-bold tracking-wider text-slate-400">
          <div className="flex items-center gap-1"><div className="w-2 h-2 rounded bg-green-400"></div> Creation</div>
          <div className="flex items-center gap-1"><div className="w-2 h-2 rounded-full bg-yellow-400 shadow-[0_0_4px_rgba(250,204,21,0.8)]"></div> Exec</div>
          <div className="flex items-center gap-1"><div className="w-2 h-2 rounded bg-red-500"></div> Exit</div>
          <div className="flex items-center gap-1"><div className="w-2 h-2 rounded bg-blue-500/40 border border-blue-400"></div> Running</div>
        </div>
      </div>
      <div className="relative w-full overflow-y-auto overflow-x-hidden max-h-[300px] border border-slate-700/50 rounded-lg bg-slate-900/50 p-2">
        {rootNodes.map(node => renderNode(node, 0))}
      </div>
    </div>
  );
}
