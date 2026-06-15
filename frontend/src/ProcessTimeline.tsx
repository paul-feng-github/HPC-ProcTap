import { useMemo } from 'react';

interface LifecycleEvent {
  id: number;
  timestamp: number;
  worker_id: string;
  rank: number;
  event_type: string;
  parent_pid: number;
  target_pid: number;
}

export function ProcessTimeline({ events }: { events: LifecycleEvent[] }) {
  const { minTime, maxTime, processLanes } = useMemo(() => {
    if (events.length === 0) return { minTime: 0, maxTime: 1, processLanes: [] };
    
    let minT = Infinity;
    let maxT = -Infinity;
    
    // Process -> start time, end time, execs
    const procMap = new Map<number, { pid: number, parent_pid: number, start: number, end: number, execs: number[] }>();
    
    events.forEach(e => {
      minT = Math.min(minT, e.timestamp);
      maxT = Math.max(maxT, e.timestamp);
      
      if (!procMap.has(e.target_pid)) {
        procMap.set(e.target_pid, {
          pid: e.target_pid,
          parent_pid: e.parent_pid || 0,
          start: e.timestamp,
          end: e.timestamp, // Will update
          execs: []
        });
      }
      
      const p = procMap.get(e.target_pid)!;
      p.end = Math.max(p.end, e.timestamp);
      
      if (e.event_type === 'EXEC') {
        p.execs.push(e.timestamp);
      }
    });
    
    // Ensure minT < maxT to avoid division by zero
    if (maxT === minT) maxT = minT + 1;
    
    const lanes = Array.from(procMap.values()).sort((a, b) => a.start - b.start);
    
    return { minTime: minT, maxTime: maxT, processLanes: lanes };
  }, [events]);

  const duration = maxTime - minTime;
  
  if (events.length === 0) return null;

  return (
    <div className="bg-slate-800/80 rounded-2xl border border-slate-700 p-4 mb-6">
      <h3 className="text-sm font-semibold text-slate-300 mb-4">Real-time Process Lifecycle</h3>
      <div className="relative w-full overflow-y-auto max-h-48" style={{ paddingBottom: '20px' }}>
        {processLanes.map(p => {
          const leftPercent = ((p.start - minTime) / duration) * 100;
          const widthPercent = Math.max(((p.end - p.start) / duration) * 100, 0.5); // At least some width
          
          return (
            <div key={p.pid} className="flex items-center text-xs mb-2 h-6 relative group">
              <div className="w-20 text-slate-400 shrink-0 tabular-nums">PID {p.pid}</div>
              <div className="flex-1 relative h-full bg-slate-800 rounded">
                <div 
                  className="absolute h-full rounded bg-blue-500/30 border border-blue-500/50"
                  style={{ left: `${leftPercent}%`, width: `${widthPercent}%` }}
                >
                  {p.execs.map(ex => {
                    const exLeft = ((ex - p.start) / Math.max(p.end - p.start, 1)) * 100;
                    return (
                      <div 
                        key={ex} 
                        className="absolute w-2 h-2 bg-yellow-400 rounded-full top-1/2 -translate-y-1/2 -translate-x-1/2"
                        style={{ left: `${exLeft}%` }}
                        title={`EXEC at ${ex}`}
                      />
                    );
                  })}
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
