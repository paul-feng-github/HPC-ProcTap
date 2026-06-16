import { useEffect, useRef } from 'react';
import * as d3 from 'd3';

export interface TreeNodeData {
  name: string;
  type: 'rank' | 'process' | 'thread' | 'frame';
  info?: string;
  children?: TreeNodeData[];
  _children?: TreeNodeData[];
}

export function TreeGraph({ data }: { data: TreeNodeData }) {
  const svgRef = useRef<SVGSVGElement>(null);
  const containerRef = useRef<HTMLDivElement>(null);

  // 1. Initialize SVG and Zoom (runs once)
  useEffect(() => {
    if (!svgRef.current || !containerRef.current) return;

    const height = containerRef.current.clientHeight;

    const svg = d3.select(svgRef.current)
      .attr("width", "100%")
      .attr("height", "100%")
      .style("background", "transparent");

    // Clear previous in case of React StrictMode double invocation
    svg.selectAll("*").remove();

    const g = svg.append("g").attr("class", "main-group");

    const zoom = d3.zoom<SVGSVGElement, unknown>()
      .scaleExtent([0.1, 3])
      .on("zoom", (e) => {
        g.attr("transform", e.transform);
      });

    svg.call(zoom as any);
    svg.call(zoom.transform as any, d3.zoomIdentity.translate(40, height / 2));

    // Create stable containers for links and nodes
    g.append("g")
      .attr("class", "links-group")
      .attr("fill", "none")
      .attr("stroke", "var(--border-focus)")
      .attr("stroke-width", 1.5)
      .attr("opacity", 0.6);

    g.append("g")
      .attr("class", "nodes-group")
      .attr("cursor", "pointer")
      .attr("pointer-events", "all");
  }, []);

  // 2. Render and Update Data
  useEffect(() => {
    if (!data || !svgRef.current || !containerRef.current) return;

    const height = containerRef.current.clientHeight;
    const svg = d3.select(svgRef.current);
    const g = svg.select("g.main-group");
    const gLink = g.select("g.links-group");
    const gNode = g.select("g.nodes-group");

    // If for some reason the groups don't exist yet, wait for next render
    if (g.empty() || gLink.empty() || gNode.empty()) return;

    const root = d3.hierarchy<TreeNodeData>(data);
    
    // Initial collapse of deep nodes (frames)
    root.descendants().forEach((d: any) => {
      if (d.depth > 1) { // Collapse frames by default
        d._children = d.children;
        d.children = null;
      }
    });

    const dx = 35; // Vertical spacing
    const dy = 250; // Horizontal spacing
    const tree = d3.tree<TreeNodeData>().nodeSize([dx, dy]);
    
    const diagonal = d3.linkHorizontal<any, any>()
      .x((d: any) => d.y)
      .y((d: any) => d.x);

    let i = 0;

    function update(source: any) {
      const duration = 250;
      const nodes = root.descendants().reverse();
      const links = root.links();

      // Compute the new tree layout
      tree(root);

      const transition = svg.transition().duration(duration);

      // Update nodes
      const node = gNode.selectAll<SVGGElement, d3.HierarchyPointNode<TreeNodeData>>("g.node")
        .data(nodes, (d: any) => d.id || (d.id = ++i));

      const nodeEnter = node.enter().append("g")
        .attr("class", "node")
        .attr("transform", () => `translate(${source.y0 || source.y},${source.x0 || source.x})`)
        .attr("fill-opacity", 0)
        .attr("stroke-opacity", 0)
        .on("click", (_event, d: any) => {
          if (d.children) {
            d._children = d.children;
            d.children = null;
          } else {
            d.children = d._children;
            d._children = null;
          }
          update(d);
        });

      // Filters for glow effect
      const defs = svg.append("defs");
      const filter = defs.append("filter").attr("id", "glow");
      filter.append("feGaussianBlur").attr("stdDeviation", "3").attr("result", "coloredBlur");
      const feMerge = filter.append("feMerge");
      feMerge.append("feMergeNode").attr("in", "coloredBlur");
      feMerge.append("feMergeNode").attr("in", "SourceGraphic");

      // Circles for nodes
      nodeEnter.append("circle")
        .attr("r", 5)
        .attr("fill", (d: any) => {
          if (d.data.type === 'process') return 'var(--accent-blue)';
          if (d.data.type === 'thread') return 'var(--accent-green)';
          if (d.data.type === 'frame') return d.data.info === 'PY' ? 'var(--accent-yellow)' : 'var(--text-muted)';
          return 'var(--accent-purple)';
        })
        .attr("stroke", "var(--bg-app)")
        .attr("stroke-width", 2)
        .style("filter", "url(#glow)");

      // Labels
      nodeEnter.append("text")
        .attr("dy", "0.31em")
        .attr("x", (d: any) => (d.children || d._children) ? -12 : 12)
        .attr("text-anchor", (d: any) => (d.children || d._children) ? "end" : "start")
        .text((d: any) => {
          if (d.data.type === 'frame' && d.data.info) {
             return `[${d.data.info}] ${d.data.name}`;
          }
          return d.data.name;
        })
        .attr("fill", (d: any) => {
          if (d.data.type === 'process') return 'var(--accent-blue)';
          if (d.data.type === 'thread') return 'var(--accent-green)';
          if (d.data.type === 'frame') return d.data.info === 'PY' ? 'var(--accent-yellow)' : 'var(--text-main)';
          return 'var(--accent-purple)';
        })
        .style("font-family", "var(--mono)")
        .style("font-size", "12px")
        .style("text-shadow", "0 2px 4px rgba(0,0,0,0.8)");

      node.merge(nodeEnter).transition(transition as any)
        .attr("transform", (d: any) => `translate(${d.y},${d.x})`)
        .attr("fill-opacity", 1)
        .attr("stroke-opacity", 1);

      node.exit().transition(transition as any)
        .attr("transform", () => `translate(${source.y},${source.x})`)
        .attr("fill-opacity", 0)
        .attr("stroke-opacity", 0)
        .remove();

      // Update links
      const link = gLink.selectAll<SVGPathElement, d3.HierarchyPointLink<TreeNodeData>>("path")
        .data(links, (d: any) => d.target.id);

      const linkEnter = link.enter().append("path")
        .attr("d", () => {
          const o = { x: source.x0 || source.x, y: source.y0 || source.y };
          return diagonal({ source: o, target: o });
        });

      link.merge(linkEnter).transition(transition as any)
        .attr("d", diagonal as any);

      link.exit().transition(transition as any)
        .attr("d", () => {
          const o = { x: source.x, y: source.y };
          return diagonal({ source: o, target: o });
        })
        .remove();

      // Stash old positions
      root.eachBefore((d: any) => {
        d.x0 = d.x;
        d.y0 = d.y;
      });
    }

    // Initialize positions
    (root as any).x0 = height / 2;
    (root as any).y0 = 0;

    update(root);
  }, [data]);

  return (
    <div ref={containerRef} className="w-full h-full relative cursor-move flex-1 min-h-0 bg-[var(--bg-app)]">
      <svg ref={svgRef} className="absolute inset-0" />
      <div className="absolute bottom-4 right-4 text-[11px] font-mono text-[var(--text-muted)] bg-[#000]/40 px-3 py-1.5 rounded-md border border-white/5 pointer-events-none backdrop-blur-sm">
        Scroll to zoom, drag to pan
      </div>
    </div>
  );
}
