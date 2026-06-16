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
  }, []);

  // Fetch trace when snapshot index changes
  useEffect(() => {
    if (!selectedRank || snapshots.length === 0) return;
    
    let active = true;
    const fetchTrace = async () => {
      setLoadingTrace(true);
      try {
        const req_id = snapshots[currentSnapshotIndex].request_id;
        const res = await fetch(`/api/traces?req_id=${req_id}`);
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
  }, [selectedRank, currentSnapshotIndex, snapshots]);
  const handleRankClick = (r: {worker_id: string, rank: number}) => {
    setSelectedRank(r);
    // Move to the latest snapshot by default
    setCurrentSnapshotIndex(snapshots.length > 0 ? snapshots.length - 1 : 0);
  };

  const renderHome = () => (
    <div className="animate-in fade-in zoom-in-95 duration-300">
      <div className="flex items-center gap-2 mb-6">
        <Server className="w-6 h-6 text-slate-400" />
        <h2 className="text-2xl font-semibold text-white">Cluster GPUs & Ranks</h2>
      </div>
      <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-6">
        {ranksList.map(r => (
          <div 
            key={`${r.worker_id}-${r.rank}`}
            onClick={() => handleRankClick(r)}
            className="group relative bg-slate-800/50 hover:bg-slate-700/50 border border-slate-700 hover:border-blue-500/50 p-6 rounded-2xl cursor-pointer transition-all hover:shadow-[0_0_30px_rgba(59,130,246,0.15)] overflow-hidden"
          >
            <div className="absolute top-0 left-0 w-full h-1 bg-gradient-to-r from-blue-500 to-cyan-400 opacity-0 group-hover:opacity-100 transition-opacity" />
            
            <div className="flex justify-between items-start mb-4">
              <div className="p-3 bg-blue-500/10 rounded-xl">
                <Cpu className="w-8 h-8 text-blue-400" />
              </div>
              <span className="px-3 py-1 bg-slate-900 rounded-full text-xs font-mono text-slate-400 border border-slate-700">
                Rank {r.rank}
              </span>
            </div>
            
            <h3 className="text-xl font-bold mb-1 text-white truncate" title={r.worker_id}>
              {r.worker_id.split('-').slice(0, 3).join('-')}
            </h3>
            <p className="text-slate-400 text-sm mb-4">
              HPC Worker Node
            </p>
            
            <div className="flex items-center gap-4 text-sm font-mono text-slate-500">
              <div className="flex items-center gap-1">
                <Layers className="w-4 h-4" />
                <span>~{r.pidCount} PIDs seen</span>
              </div>
            </div>
          </div>
        ))}
        
        {ranksList.length === 0 && (
          <div className="col-span-full py-12 text-center text-slate-500 border border-dashed border-slate-700 rounded-2xl">
            No ranks discovered yet. Is the workload running?
          </div>
        )}
      </div>
    </div>
  );

  const treeData = useMemo(() => {
    if (!selectedRank) return null;
    
    // Filter processes for this rank
    const displayProcs = currentTrace?.processes.filter(p => p.worker_id === selectedRank.worker_id && p.rank === selectedRank.rank) || [];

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
      <div className="animate-in slide-in-from-right-8 duration-300 flex flex-col h-full min-h-[1200px]">
        <button 
          onClick={() => setSelectedRank(null)}
          className="flex items-center gap-2 text-slate-400 hover:text-white transition-colors mb-6 w-fit px-3 py-1.5 rounded-lg hover:bg-slate-800"
        >
          <ArrowLeft className="w-5 h-5" />
          Back to Overview
        </button>

        <div className="bg-slate-800/80 border border-slate-700 rounded-2xl shadow-2xl flex-1 flex flex-col min-h-0 overflow-hidden backdrop-blur-sm">
          <div className="p-6 border-b border-slate-700/50 bg-slate-800/50 flex justify-between items-end gap-8">
            <div>
              <h2 className="text-3xl font-bold text-white mb-2">Rank {selectedRank.rank}</h2>
              <p className="text-slate-400 font-mono text-sm flex items-center gap-2">
                <Server className="w-4 h-4" />
                {selectedRank.worker_id}
              </p>
            </div>
            
            {snapshots.length > 0 && (
              <div className="bg-slate-900/80 border border-slate-700/50 rounded-xl p-4 w-[400px]">
                <div className="flex justify-between items-center mb-4">
                  <span className="text-sm font-semibold text-slate-300 flex items-center gap-2">
                    <Clock className="w-4 h-4 text-blue-400" />
                    Time Scrubber
                  </span>
                  <span className="text-xs font-mono text-blue-300 bg-blue-500/10 px-2.5 py-1 rounded-md border border-blue-500/20 shadow-[0_0_10px_rgba(59,130,246,0.1)]">
                    {new Date(currentSnap.timestamp * 1000).toLocaleTimeString()}
                  </span>
                </div>
                <input 
                  type="range" 
                  min="0" 
                  max={snapshots.length - 1} 
                  value={currentSnapshotIndex}
                  onChange={(e) => setCurrentSnapshotIndex(parseInt(e.target.value))}
                  className="w-full accent-blue-500 cursor-grab active:cursor-grabbing"
                />
                <div className="flex justify-between text-[10px] text-slate-500 mt-2 font-mono">
                  <span>{new Date(snapshots[0].timestamp * 1000).toLocaleTimeString()}</span>
                  <span className="opacity-50">Snap {currentSnap.request_id}</span>
                  <span>{new Date(snapshots[snapshots.length-1].timestamp * 1000).toLocaleTimeString()}</span>
                </div>
              </div>
            )}
          </div>

          <div className="px-6 pt-6 bg-slate-900/30">
            <ProcessTimeline events={events.filter(e => e.worker_id === selectedRank.worker_id && (e.rank === selectedRank.rank || e.rank === 0))} />
          </div>

          <div className="flex-1 flex flex-col min-h-[800px] bg-slate-900/30 relative">
            {loadingTrace ? (
              <div className="flex flex-col items-center justify-center h-full text-slate-400 gap-4">
                <div className="w-8 h-8 border-4 border-blue-500 border-t-transparent rounded-full animate-spin shadow-[0_0_15px_rgba(59,130,246,0.3)]" />
                Loading trace data...
              </div>
            ) : treeData.children.length > 0 ? (
              <TreeGraph data={treeData} />
            ) : (
              <div className="flex items-center justify-center h-full text-slate-500 italic">
                No active processes found for this rank at this timestamp.
              </div>
            )}
          </div>
        </div>
      </div>
    );
  };

  return (
    <div className="min-h-screen bg-slate-950 text-slate-100 p-8 selection:bg-blue-500/30">
      <header className="mb-8 flex items-center justify-between max-w-[1600px] mx-auto">
        <div className="flex items-center gap-4">
          <div className="bg-blue-500/10 p-2 rounded-xl border border-blue-500/20 shadow-[0_0_15px_rgba(59,130,246,0.15)]">
            <Activity className="w-8 h-8 text-blue-400" />
          </div>
          <div>
            <h1 className="text-2xl font-bold bg-gradient-to-r from-blue-400 to-cyan-300 bg-clip-text text-transparent">
              HPC StackTap
            </h1>
            <p className="text-slate-500 text-sm font-mono">Real-time Stack Trace Telemetry</p>
          </div>
        </div>
      </header>

      <main className="flex-1 min-h-0 flex flex-col p-6 overflow-y-auto">
        {selectedRank ? renderDetail() : renderHome()}
      </main>
    </div>
  );
}

export default App;
