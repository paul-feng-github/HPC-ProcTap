import { useEffect, useState, useMemo } from 'react';
import { Activity, Server, ArrowLeft, Clock, Cpu, Layers } from 'lucide-react';
import './App.css';



interface SnapshotMarker {
  request_id: number;
  timestamp: number;
}

interface FrameDump {
  is_python: boolean;
  function_name: string;
}

interface ThreadDump {
  tid: number;
  name: string | null;
  state?: string | null;
  frames: FrameDump[];
}

interface ProcessDump {
  pid: number;
  parent_pid: number | null;
  rank: number;
  worker_id: string;
  threads: ThreadDump[];
}

interface TraceResponse {
  request_id: number;
  processes: ProcessDump[];
}

import { TreeGraph } from './TreeGraph';
import { ProcessTimeline } from './ProcessTimeline';

function App() {
  const [ranksList, setRanksList] = useState<{worker_id: string, rank: number, pidCount: number}[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotMarker[]>([]);
  const [events, setEvents] = useState<any[]>([]);
  
  const [selectedRank, setSelectedRank] = useState<{worker_id: string, rank: number} | null>(null);
  
  const [currentSnapshotIndex, setCurrentSnapshotIndex] = useState<number>(0);
  const [currentTrace, setCurrentTrace] = useState<TraceResponse | null>(null);
  const [loadingTrace, setLoadingTrace] = useState(false);

  useEffect(() => {
    const fetchData = async () => {
      try {
        const [ranksRes, snapsRes, eventsRes] = await Promise.all([
          fetch('/api/ranks'),
          fetch('/api/timeline/snapshots'),
          fetch('/api/timeline/events')
        ]);
        
        if (ranksRes.ok) setRanksList(await ranksRes.json());
        if (snapsRes.ok) {
          const snaps: SnapshotMarker[] = await snapsRes.json();
          // Sort by timestamp
          snaps.sort((a, b) => a.timestamp - b.timestamp);
          setSnapshots(snaps);
        }
        if (eventsRes.ok) {
          const evts: any[] = await eventsRes.json();
          evts.sort((a, b) => a.timestamp - b.timestamp);
          setEvents(evts);
        }
      } catch (err) {
        console.error("Failed to fetch timeline data", err);
      }
    };
    fetchData();
    const interval = setInterval(fetchData, 5000);
    return () => clearInterval(interval);
  }, []);

  const currentReqId = snapshots[currentSnapshotIndex]?.request_id;
  const workerId = selectedRank?.worker_id;
  const rankId = selectedRank?.rank;

  // Fetch trace only when the specific snapshot request_id or rank changes
  useEffect(() => {
    if (!workerId || !currentReqId) return;
    
    let active = true;
    const fetchTrace = async () => {
      setLoadingTrace(true);
      try {
        const res = await fetch(`/api/traces?req_id=${currentReqId}`);
        if (res.ok) {
          const trace: TraceResponse = await res.json();
          if (active) setCurrentTrace(trace);
        }
      } catch (err) {
        console.error(err);
      } finally {
        if (active) setLoadingTrace(false);
      }
    };
    fetchTrace();
    
    return () => { active = false; };
  }, [workerId, rankId, currentReqId]);
  const handleRankClick = (r: {worker_id: string, rank: number}) => {
    setSelectedRank(r);
    // Move to the latest snapshot by default
    setCurrentSnapshotIndex(snapshots.length > 0 ? snapshots.length - 1 : 0);
  };

  const renderHome = () => (
    <div className="animate-in fade-in zoom-in-95 duration-500 w-full max-w-[1600px] mx-auto px-8">
      <div className="flex items-center gap-3 mb-8">
        <Server className="w-5 h-5 text-[var(--text-muted)]" />
        <h2 className="text-xl font-medium text-[var(--text-main)] m-0">Cluster Overview</h2>
      </div>
      <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">
        {ranksList.map(r => (
          <div 
            key={`${r.worker_id}-${r.rank}`}
            onClick={() => handleRankClick(r)}
            className="group glass-panel hover:bg-[var(--bg-panel-hover)] hover:border-[var(--border-focus)] p-5 rounded-xl cursor-pointer transition-all duration-300 hover:-translate-y-1 overflow-hidden"
          >
            <div className="flex justify-between items-start mb-6">
              <div className="p-2.5 bg-[var(--accent-blue)]/10 rounded-lg border border-[var(--accent-blue)]/20 shadow-[0_0_15px_rgba(59,130,246,0.1)]">
                <Cpu className="w-6 h-6 text-[var(--accent-blue)]" />
              </div>
              <span className="px-2.5 py-1 bg-[#000]/30 rounded text-[11px] font-mono font-medium text-[var(--text-muted)] border border-white/5">
                RANK {r.rank}
              </span>
            </div>
            
            <h3 className="text-lg font-semibold mb-1 text-white truncate" title={r.worker_id}>
              {r.worker_id.split('-').slice(0, 3).join('-')}
            </h3>
            <p className="text-[13px] text-[var(--text-muted)] mb-5">
              HPC Worker Node
            </p>
            
            <div className="flex items-center gap-3 text-xs font-mono text-[var(--text-muted)] border-t border-[var(--border)] pt-4">
              <div className="flex items-center gap-1.5 group-hover:text-[var(--text-main)] transition-colors">
                <Layers className="w-3.5 h-3.5" />
                <span>{r.pidCount} PIDs tracked</span>
              </div>
            </div>
          </div>
        ))}
        
        {ranksList.length === 0 && (
          <div className="col-span-full py-16 flex flex-col items-center justify-center text-[var(--text-muted)] border border-dashed border-[var(--border)] rounded-2xl bg-[var(--bg-panel)]/30">
            <Activity className="w-8 h-8 mb-4 opacity-50 animate-pulse" />
            <p className="font-medium text-[15px]">Awaiting telemetry data...</p>
            <p className="text-[13px] opacity-70 mt-1">Is the PyTorch/Nemotron workload running?</p>
          </div>
        )}
      </div>
    </div>
  );

  const treeData = useMemo(() => {
    if (!selectedRank) return null;
    
    // Filter and sort processes for this rank deterministically by PID
    const displayProcs = [...(currentTrace?.processes || [])]
      .filter(p => p.worker_id === selectedRank.worker_id && p.rank === selectedRank.rank)
      .sort((a, b) => a.pid - b.pid);

    // Build forest structure from processes
    // D3 needs a single root node.
    const data: any = {
      name: `Rank ${selectedRank.rank} (${selectedRank.worker_id})`,
      type: 'rank',
      children: []
    };

    // Map PID -> ProcessNodeData
    const procMap = new Map<number, any>();
    displayProcs.forEach(p => {
      procMap.set(p.pid, { 
        name: `Process ${p.pid}`,
        type: 'process',
        children: (p.threads || []).map(t => ({
          name: `Thread ${t.tid} ${t.name ? `(${t.name})` : ''} ${t.state ? `[${t.state}]` : ''}`.trim(),
          type: 'thread',
          children: (t.frames || []).map((f, i) => ({
            name: `${i.toString().padStart(2, '0')} ${f.function_name}`,
            type: 'frame',
            info: f.is_python ? 'PY' : 'C'
          }))
        }))
      });
    });
    
    procMap.forEach(pData => {
      // Find original process to check parent_pid
      const orig = displayProcs.find(p => `Process ${p.pid}` === pData.name);
      
      // Prevent circular dependencies (e.g. self-referencing parent or loops)
      let isCycle = false;
      let curr = orig?.parent_pid;
      let depth = 0;
      while (curr && procMap.has(curr) && depth < 50) {
        if (curr === orig?.pid) { isCycle = true; break; }
        curr = displayProcs.find(p => p.pid === curr)?.parent_pid;
        depth++;
      }

      if (orig?.parent_pid && procMap.has(orig.parent_pid) && !isCycle) {
        procMap.get(orig.parent_pid)!.children.push(pData);
      } else {
        data.children.push(pData);
      }
    });
    return data;
  }, [currentTrace, selectedRank]);

  const renderDetail = () => {
    if (!selectedRank) return null;

    const currentSnap = snapshots[currentSnapshotIndex] || snapshots[0];
    if (!currentSnap) return null; // Safe guard against empty snapshots during fast rendering

    return (
      <div className="animate-in slide-in-from-right-8 duration-500 flex flex-col flex-1 w-full max-w-[1600px] mx-auto px-8">
        <button 
          onClick={() => setSelectedRank(null)}
          className="flex items-center gap-2 text-[var(--text-muted)] hover:text-white transition-colors mb-4 w-fit px-3 py-1.5 rounded-lg hover:bg-[var(--bg-panel)] font-medium text-[14px]"
        >
          <ArrowLeft className="w-4 h-4" />
          Back to Overview
        </button>

        <div className="glass-panel rounded-2xl flex flex-col mb-6 overflow-hidden">
          <div className="p-5 border-b border-[var(--border)] bg-[#000]/20 flex justify-between items-end gap-8 shrink-0">
            <div>
              <h2 className="text-2xl font-semibold text-white mb-1.5 flex items-center gap-3">
                <span className="w-2 h-2 rounded-full bg-[var(--accent-green)] glow-text-green inline-block"></span>
                Rank {selectedRank.rank}
              </h2>
              <p className="text-[var(--text-muted)] font-mono text-[12px] flex items-center gap-1.5">
                <Server className="w-3.5 h-3.5" />
                {selectedRank.worker_id}
              </p>
            </div>
            
            {snapshots.length > 0 && (
              <div className="bg-[#000]/40 border border-white/5 rounded-xl p-3 w-[400px]">
                <div className="flex justify-between items-center mb-3">
                  <span className="text-[12px] font-medium text-[var(--text-muted)] flex items-center gap-1.5">
                    <Clock className="w-3.5 h-3.5 text-[var(--accent-blue)]" />
                    Timeline Scrubber
                  </span>
                  <span className="text-[11px] font-mono text-[var(--accent-blue)] bg-[var(--accent-blue)]/10 px-2 py-0.5 rounded border border-[var(--accent-blue)]/20 shadow-[0_0_10px_rgba(59,130,246,0.1)]">
                    {new Date(currentSnap.timestamp * 1000).toLocaleTimeString()}
                  </span>
                </div>
                <input 
                  type="range" 
                  min="0" 
                  max={snapshots.length - 1} 
                  value={currentSnapshotIndex}
                  onChange={(e) => setCurrentSnapshotIndex(parseInt(e.target.value))}
                  className="w-full accent-[var(--accent-blue)] cursor-grab active:cursor-grabbing h-1 bg-[var(--border)] rounded-full appearance-none"
                />
                <div className="flex justify-between text-[10px] text-[var(--text-muted)] mt-2 font-mono">
                  <span>{new Date(snapshots[0].timestamp * 1000).toLocaleTimeString()}</span>
                  <span className="opacity-40">Snap {currentSnap.request_id}</span>
                  <span>{new Date(snapshots[snapshots.length-1].timestamp * 1000).toLocaleTimeString()}</span>
                </div>
              </div>
            )}
          </div>

          <div className="h-[250px] shrink-0 border-b border-[var(--border)] bg-[var(--bg-app)]/50 relative overflow-hidden">
            <div className="absolute top-2 left-4 z-10 text-[10px] font-mono text-[var(--text-muted)] font-medium uppercase tracking-wider">
              Process Lifecycle (eBPF)
            </div>
            <ProcessTimeline events={events.filter(e => e.worker_id === selectedRank.worker_id && (e.rank === selectedRank.rank || e.rank === 0))} />
          </div>

          <div className="flex-1 min-h-[800px] bg-[var(--bg-app)]/80 relative flex flex-col">
            <div className="absolute top-4 left-4 z-10 text-[10px] font-mono text-[var(--text-muted)] font-medium uppercase tracking-wider">
              Active Stack Traces (ptrace/Py-Spy)
            </div>
            {loadingTrace ? (
              <div className="flex flex-col items-center justify-center h-full text-[var(--text-muted)] gap-4">
                <div className="w-8 h-8 border-2 border-[var(--accent-blue)] border-t-transparent rounded-full animate-spin shadow-[0_0_15px_rgba(59,130,246,0.3)]" />
                <span className="font-mono text-sm">Decoding stack frames...</span>
              </div>
            ) : treeData?.children.length > 0 ? (
              <TreeGraph data={treeData} />
            ) : (
              <div className="flex flex-col items-center justify-center h-full text-[var(--text-muted)]">
                <Layers className="w-10 h-10 mb-4 opacity-30" />
                <span className="italic text-sm">No active processes captured for this snapshot.</span>
              </div>
            )}
          </div>
        </div>
      </div>
    );
  };

  return (
    <div className="min-h-screen w-screen bg-[var(--bg-app)] text-[var(--text-main)] flex flex-col selection:bg-[var(--accent-blue)]/30">
      <header className="h-[72px] shrink-0 border-b border-[var(--border)] flex items-center px-8 bg-[#000]/10 backdrop-blur-md relative z-20">
        <div className="flex items-center gap-3">
          <div className="bg-[var(--accent-blue)]/10 p-2 rounded-lg border border-[var(--accent-blue)]/20 shadow-[0_0_15px_rgba(59,130,246,0.15)] flex items-center justify-center">
            <Activity className="w-5 h-5 text-[var(--accent-blue)]" />
          </div>
          <div>
            <h1 className="text-lg font-semibold bg-gradient-to-r from-blue-400 to-indigo-300 bg-clip-text text-transparent m-0 tracking-tight">
              HPC StackTap
            </h1>
            <p className="text-[var(--text-muted)] text-[11px] font-mono leading-none mt-0.5">Diagnostic Telemetry Platform</p>
          </div>
        </div>
      </header>

      <main className="flex-1 flex flex-col pt-8 pb-8 relative z-10 overflow-y-auto">
        {selectedRank ? renderDetail() : renderHome()}
      </main>
    </div>
  );
}

export default App;
