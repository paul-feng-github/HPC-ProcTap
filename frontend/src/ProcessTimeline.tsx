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
  const [hoverState, setHoverState] = useState<{ node: ProcessTimelineNode, x: number, y: number } | null>(null);

  const formatTime = (ts: number) => {
    return new Date(ts).toISOString().substring(11, 23);
  };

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
                  ? "bg-[#000]/30 border-[var(--border)]" 
                  : "bg-[var(--accent-blue)]/20 border-[var(--accent-blue)]/50 shadow-[0_0_10px_rgba(59,130,246,0.15)]"
              }`}
              style={{ left: `${leftPercent}%`, width: `${widthPercent}%` }}
              onMouseEnter={(e) => {
                const rect = e.currentTarget.getBoundingClientRect();
                setHoverState({ node, x: rect.left + rect.width / 2, y: rect.top });
              }}
              onMouseLeave={() => setHoverState(null)}
            >
              {/* Creation marker */}
              <div className="absolute left-0 w-[4px] h-full bg-[var(--accent-green)] rounded-l pointer-events-none" />
              
              {/* Exit marker */}
              {node.exited && (
                <div className="absolute right-0 w-[4px] h-full bg-[#ef4444] rounded-r pointer-events-none" />
              )}

              {/* Exec markers */}
              {node.execs.map(ex => {
                const exLeft = ((ex - node.start) / Math.max(node.end - node.start, 1)) * 100;
                return (
                  <div 
                    key={ex} 
                    className="absolute w-2 h-2 bg-yellow-400 rounded-full top-1/2 -translate-y-1/2 -translate-x-1/2 z-10 shadow-[0_0_4px_rgba(250,204,21,0.8)] pointer-events-none"
                    style={{ left: `${exLeft}%` }}
                  />
                );
              })}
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
    <div className="w-full h-full flex flex-col p-4 pt-8">
      <div className="flex justify-end items-center mb-3">
        <div className="flex gap-4 text-[10px] font-mono tracking-wider text-[var(--text-muted)]">
          <div className="flex items-center gap-1.5"><div className="w-2 h-2 rounded-sm bg-[var(--accent-green)]"></div> CREATION</div>
          <div className="flex items-center gap-1.5"><div className="w-2 h-2 rounded-full bg-[var(--accent-yellow)] shadow-[0_0_4px_rgba(245,158,11,0.8)]"></div> EXEC</div>
          <div className="flex items-center gap-1.5"><div className="w-2 h-2 rounded-sm bg-[#ef4444]"></div> EXIT</div>
          <div className="flex items-center gap-1.5"><div className="w-2 h-2 rounded-sm bg-[var(--accent-blue)]/20 border border-[var(--accent-blue)]/50"></div> RUNNING</div>
        </div>
      </div>
      <div className="relative w-full flex-1 overflow-y-auto overflow-x-hidden border border-[var(--border)] rounded-xl bg-[#000]/20 p-3 scroll-smooth">
        {rootNodes.length > 0 ? rootNodes.map(node => renderNode(node, 0)) : (
          <div className="h-full flex items-center justify-center text-[var(--text-muted)] italic text-sm">
            Waiting for lifecycle events...
          </div>
        )}
      </div>
      
      {/* Global Portal-like Tooltip */}
      {hoverState && (
        <div 
          className="fixed z-[100] w-64 glass-panel rounded-xl p-3.5 flex-col gap-1.5 text-[11px] text-[var(--text-muted)] pointer-events-none flex shadow-2xl"
          style={{ 
            left: `${hoverState.x}px`, 
            top: `${hoverState.y - 8}px`,
            transform: 'translate(-50%, -100%)'
          }}
        >
          <div className="flex justify-between items-center mb-1.5">
            <span className="font-semibold text-[var(--text-main)] text-sm">PID {hoverState.node.pid}</span>
            <span className={`px-2 py-0.5 rounded text-[10px] font-bold ${hoverState.node.exited ? 'bg-[#000]/40 text-[var(--text-muted)] border border-white/5' : 'bg-[var(--accent-blue)]/20 text-[var(--accent-blue)] border border-[var(--accent-blue)]/30'}`}>
              {hoverState.node.exited ? 'Exited' : 'Running'}
            </span>
          </div>
          <div className="flex justify-between border-b border-[var(--border)] pb-1">
            <span className="text-[var(--text-muted)]">Parent PID:</span>
            <span className="font-mono text-[var(--text-main)]">{hoverState.node.parent_pid === 0 ? 'N/A' : hoverState.node.parent_pid}</span>
          </div>
          <div className="flex justify-between">
            <span className="text-[var(--text-muted)]">Created:</span>
            <span className="font-mono text-[var(--text-main)]">{formatTime(hoverState.node.start)}</span>
          </div>
          <div className="flex justify-between">
            <span className="text-[var(--text-muted)]">Exited:</span>
            <span className="font-mono text-[var(--text-main)]">{hoverState.node.exited ? formatTime(hoverState.node.end) : '—'}</span>
          </div>
          <div className="flex justify-between">
            <span className="text-[var(--text-muted)]">Duration:</span>
            <span className="font-mono text-[var(--text-main)]">{Math.max(0, (hoverState.node.exited ? hoverState.node.end : now) - hoverState.node.start)} ms</span>
          </div>
          {hoverState.node.execs.length > 0 && (
            <div className="flex justify-between mt-1 pt-1 border-t border-[var(--border)]">
              <span className="text-[var(--text-muted)]">Exec Calls:</span>
              <span className="font-mono text-[var(--accent-yellow)]">{hoverState.node.execs.length}</span>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
