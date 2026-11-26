import type { Node } from "../../data";
import type { PlanNodeMeta } from "./types";

export interface LayoutNode {
  node: Node;
  meta: PlanNodeMeta;
  depth: number;
  column: number;
  x: number;
  y: number;
}

export interface LayoutEdge {
  id: string;
  from: string;
  to: string;
  path: string;
  unknown: boolean;
}

export interface PlanLayout {
  nodes: LayoutNode[];
  edges: LayoutEdge[];
  width: number;
  height: number;
  issues: string[];
}

const NODE_WIDTH = 240;
const NODE_HEIGHT = 128;
const NODE_GAP_X = 48;
const NODE_GAP_Y = 36;
const EDGE_MARGIN = 14;
const EDGE_CURVE = 24;

export function planLayout(
  nodes: Node[],
  metadata: Record<string, PlanNodeMeta>,
): PlanLayout {
  const byId = new Map(nodes.map((node) => [node.id, node]));
  const depths = new Map<string, number>();
  const visiting = new Set<string>();
  const issues: string[] = [];

  function resolveDepth(nodeId: string, trail: string[]): number {
    const known = depths.get(nodeId);
    if (known !== undefined) {
      return known;
    }
    if (!byId.has(nodeId)) {
      issues.push(`依赖 ${nodeId} 不存在，已按前端容错跳过。`);
      return 0;
    }
    if (visiting.has(nodeId)) {
      issues.push(`检测到循环依赖：${[...trail, nodeId].join(" -> ")}，该链路停止分层。`);
      return 0;
    }
    visiting.add(nodeId);
    const node = byId.get(nodeId);
    const deps = node?.deps ?? [];
    let depth = 0;
    for (const dep of deps) {
      depth = Math.max(depth, resolveDepth(dep, [...trail, nodeId]) + 1);
    }
    visiting.delete(nodeId);
    depths.set(nodeId, depth);
    return depth;
  }

  for (const node of nodes) {
    resolveDepth(node.id, []);
  }
  for (const node of nodes) {
    if (!depths.has(node.id)) {
      depths.set(node.id, 0);
    }
  }

  const maxDepth = Math.max(0, ...Array.from(depths.values(), (depth) => depth + 1));
  const columns: string[][] = Array.from({ length: maxDepth }, () => []);
  for (const node of nodes) {
    columns[depths.get(node.id) ?? 0].push(node.id);
  }

  const laidOut: LayoutNode[] = [];
  const positions = new Map<string, { x: number; y: number }>();
  columns.forEach((column, depth) => {
    column.forEach((nodeId, index) => {
      const node = byId.get(nodeId);
      if (!node) {
        return;
      }
      const x = depth * (NODE_WIDTH + NODE_GAP_X);
      const y = index * (NODE_HEIGHT + NODE_GAP_Y);
      positions.set(nodeId, { x, y });
      laidOut.push({
        node,
        meta: metadata[node.id] ?? {
          title: null,
          role: null,
          model: null,
          effort: null,
          objective: null,
        },
        depth,
        column: index,
        x,
        y,
      });
    });
  });

  const edges: LayoutEdge[] = [];
  for (const node of nodes) {
    for (const dep of node.deps ?? []) {
      const from = positions.get(dep);
      const to = positions.get(node.id);
      if (!from || !to) {
        continue;
      }
      const x1 = from.x + NODE_WIDTH;
      const x2 = to.x;
      const y1 = from.y + NODE_HEIGHT / 2;
      const y2 = to.y + NODE_HEIGHT / 2;
      const xMid = (x1 + x2) / 2;
      const xStart = Math.max(x1, x2 - EDGE_CURVE);
      const xEnd = Math.min(x2, x1 + EDGE_CURVE);
      const path =
        `M ${xStart} ${y1} ` +
        `L ${Math.min(xMid, xStart + 1)} ${y1} ` +
        `C ${xMid} ${y1}, ${xMid} ${y2}, ${xEnd} ${y2} ` +
        `L ${x2 - 2} ${y2}`;
      edges.push({
        id: `${dep}->${node.id}`,
        from: dep,
        to: node.id,
        path,
        unknown: false,
      });
    }
  }

  const rowCount = Math.max(1, ...columns.map((column) => column.length));
  const width = Math.max(
    NODE_WIDTH,
    columns.length * NODE_WIDTH + Math.max(0, columns.length - 1) * NODE_GAP_X,
  );
  const height = Math.max(
    NODE_HEIGHT,
    rowCount * NODE_HEIGHT + Math.max(0, rowCount - 1) * NODE_GAP_Y,
  );

  return {
    nodes: laidOut,
    edges,
    width: width + EDGE_MARGIN * 2,
    height: height + EDGE_MARGIN * 2,
    issues: Array.from(new Set(issues)),
  };
}
