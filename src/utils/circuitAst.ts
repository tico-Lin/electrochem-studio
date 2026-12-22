export type ElementKind = "R" | "C" | "Q" | "W" | "L" | "Wo" | "Ws";

export type CircuitNode =
  | {
      type: "Element";
      value: {
        label: string;
        kind: ElementKind;
        param_offset?: number;
      };
    }
  | {
      type: "Series";
      value: CircuitNode[];
    }
  | {
      type: "Parallel";
      value: CircuitNode[];
    };

export const CIRCUIT_PRESETS: Record<string, string> = {
  randles: "R0-p(C1,R1)",
  randles_cpe: "R0-p(Q1,R1)",
  randles_warburg: "R0-p(Q1,R1-W1)",
  randles_cpe_warburg: "R0-p(Q1,R1-W1)",
  dual_time_constant: "R0-p(Q1,R1)-p(Q2,R2)",
  dual_rc: "R0-p(Q1,R1)-p(Q2,R2)",
  voigt2: "R0-p(Q1,R1)-p(Q2,R2)",
  blocking_electrode: "R0-Q1",
};

export function resolveCircuitPreset(expr: string): string {
  const key = expr.trim().toLowerCase();
  return CIRCUIT_PRESETS[key] ?? expr.trim();
}

type Tok =
  | { kind: "ident"; text: string }
  | { kind: "lparen" }
  | { kind: "rparen" }
  | { kind: "comma" }
  | { kind: "series" }
  | { kind: "parallel" }
  | { kind: "pfunc" };

function tokenizeCircuit(s: string): Tok[] {
  const out: Tok[] = [];
  let i = 0;
  while (i < s.length) {
    const c = s[i];
    if (/\s/.test(c)) {
      i++;
      continue;
    }
    if (c === "(") {
      out.push({ kind: "lparen" });
      i++;
    } else if (c === ")") {
      out.push({ kind: "rparen" });
      i++;
    } else if (c === ",") {
      out.push({ kind: "comma" });
      i++;
    } else if (c === "-" || c === "+") {
      out.push({ kind: "series" });
      i++;
    } else if (c === "|") {
      out.push({ kind: "parallel" });
      i++;
      if (i < s.length && s[i] === "|") i++;
    } else if (/[A-Za-z]/.test(c)) {
      const start = i;
      while (i < s.length && /[A-Za-z0-9_]/.test(s[i])) i++;
      const ident = s.slice(start, i);
      if ((ident === "p" || ident === "P") && s[i] === "(") {
        out.push({ kind: "pfunc" });
      } else {
        out.push({ kind: "ident", text: ident });
      }
    } else {
      throw new Error(`Unexpected token '${c}' in circuit expression`);
    }
  }
  return out;
}

export function inferElementKind(label: string): ElementKind {
  const low = label.toLowerCase();
  if (low.startsWith("wo")) return "Wo";
  if (low.startsWith("ws")) return "Ws";
  if (low.startsWith("cpe") || low.startsWith("q")) return "Q";
  if (low.startsWith("r")) return "R";
  if (low.startsWith("c")) return "C";
  if (low.startsWith("l")) return "L";
  if (low.startsWith("w")) return "W";
  throw new Error(`Unknown circuit element '${label}'`);
}

class Parser {
  private pos = 0;
  constructor(private readonly toks: Tok[]) {}

  peek(): Tok | undefined {
    return this.toks[this.pos];
  }
  next(): Tok | undefined {
    return this.toks[this.pos++];
  }

  parseSeries(): CircuitNode {
    const items: CircuitNode[] = [this.parseParallelInfix()];
    while (this.peek()?.kind === "series") {
      this.next();
      items.push(this.parseParallelInfix());
    }
    return items.length === 1 ? items[0] : { type: "Series", value: items };
  }

  private parseParallelInfix(): CircuitNode {
    const items: CircuitNode[] = [this.parseAtom()];
    while (this.peek()?.kind === "parallel") {
      this.next();
      items.push(this.parseAtom());
    }
    return items.length === 1 ? items[0] : { type: "Parallel", value: items };
  }

  private parseAtom(): CircuitNode {
    const tok = this.next();
    if (!tok) throw new Error("Unexpected end of circuit string");
    if (tok.kind === "pfunc") {
      const lp = this.next();
      if (lp?.kind !== "lparen") throw new Error("Expected '(' after p");
      const branches: CircuitNode[] = [this.parseSeries()];
      while (this.peek()?.kind === "comma") {
        this.next();
        branches.push(this.parseSeries());
      }
      const rp = this.next();
      if (rp?.kind !== "rparen") throw new Error("Expected ')' closing p(...)");
      return branches.length === 1 ? branches[0] : { type: "Parallel", value: branches };
    }
    if (tok.kind === "lparen") {
      const inner = this.parseSeries();
      const rp = this.next();
      if (rp?.kind !== "rparen") throw new Error("Expected matching ')'");
      return inner;
    }
    if (tok.kind === "ident") {
      const kind = inferElementKind(tok.text);
      return {
        type: "Element",
        value: { label: tok.text, kind },
      };
    }
    throw new Error(`Unexpected token '${tok.kind}'`);
  }

  isDone(): boolean {
    return this.pos >= this.toks.length;
  }
}

/** Parse equivalent circuit expression (e.g. `R0-p(Q1,R1-W1)`) into Rust-compatible `CircuitNode` AST. */
export function parseCircuitAst(expr: string): CircuitNode {
  const resolved = resolveCircuitPreset(expr);
  if (!resolved) {
    throw new Error("Empty circuit expression");
  }
  const toks = tokenizeCircuit(resolved);
  const parser = new Parser(toks);
  const root = parser.parseSeries();
  if (!parser.isDone()) {
    throw new Error(`Trailing tokens in circuit expression '${resolved}'`);
  }
  return root;
}

/** Losslessly serialize a `CircuitNode` AST back to canonical syntax (`R0-p(Q1,R1-W1)`). */
export function formatCircuitAst(node: CircuitNode): string {
  if (node.type === "Element") return node.value.label;
  if (node.type === "Series") {
    return node.value
      .map(formatCircuitAst)
      .filter((s) => s.length > 0)
      .join("-");
  }
  const inner = node.value
    .map(formatCircuitAst)
    .filter((s) => s.length > 0)
    .join(",");
  return `p(${inner})`;
}

/** Collect all element labels currently in the AST so newly added blocks receive unique IDs. */
export function collectElementLabels(node: CircuitNode, out = new Set<string>()): Set<string> {
  if (node.type === "Element") {
    out.add(node.value.label);
  } else {
    for (const ch of node.value) collectElementLabels(ch, out);
  }
  return out;
}

export function nextElementLabel(root: CircuitNode | null, kind: ElementKind): string {
  const used = root ? collectElementLabels(root) : new Set<string>();
  const prefix = kind === "Wo" || kind === "Ws" ? kind : kind;
  const startNum = kind === "R" ? 0 : 1;
  for (let n = startNum; n < 99; n++) {
    const cand = `${prefix}${n}`;
    if (!used.has(cand)) return cand;
  }
  return `${prefix}${used.size + 1}`;
}

export function normalizeAst(node: CircuitNode): CircuitNode {
  if (node.type === "Element") return node;
  const flat: CircuitNode[] = [];
  for (const ch of node.value) {
    const norm = normalizeAst(ch);
    if (norm.type === node.type) {
      flat.push(...norm.value);
    } else {
      flat.push(norm);
    }
  }
  if (flat.length === 1) return flat[0];
  return { type: node.type, value: flat };
}

export function getNodeAtPath(root: CircuitNode, path: number[]): CircuitNode | null {
  let cur: CircuitNode = root;
  for (const idx of path) {
    if (cur.type === "Element" || idx < 0 || idx >= cur.value.length) return null;
    cur = cur.value[idx];
  }
  return cur;
}

function updateAtPath(
  node: CircuitNode,
  path: number[],
  updater: (target: CircuitNode) => CircuitNode | null
): CircuitNode | null {
  if (path.length === 0) {
    return updater(node);
  }
  if (node.type === "Element") return node;
  const [head, ...rest] = path;
  if (head < 0 || head >= node.value.length) return node;
  const nextChildren: CircuitNode[] = [];
  for (let i = 0; i < node.value.length; i++) {
    if (i === head) {
      const updated = updateAtPath(node.value[i], rest, updater);
      if (updated !== null) nextChildren.push(updated);
    } else {
      nextChildren.push(node.value[i]);
    }
  }
  if (nextChildren.length === 0) return null;
  if (nextChildren.length === 1) return nextChildren[0];
  return { type: node.type, value: nextChildren };
}

/** Add an element in series at root (or appended in series with the node at `targetPath`). */
export function appendSeriesElement(
  root: CircuitNode,
  kind: ElementKind,
  targetPath: number[] = []
): CircuitNode {
  const newEl: CircuitNode = {
    type: "Element",
    value: { label: nextElementLabel(root, kind), kind },
  };
  const updated = updateAtPath(root, targetPath, (target) => {
    if (target.type === "Series") {
      return { type: "Series", value: [...target.value, newEl] };
    }
    return { type: "Series", value: [target, newEl] };
  });
  return normalizeAst(updated ?? newEl);
}

/** Wrap the node at `targetPath` in a Parallel block alongside a new element (or add branch if already Parallel). */
export function addParallelElement(
  root: CircuitNode,
  kind: ElementKind,
  targetPath: number[]
): CircuitNode {
  const newEl: CircuitNode = {
    type: "Element",
    value: { label: nextElementLabel(root, kind), kind },
  };
  const updated = updateAtPath(root, targetPath, (target) => {
    if (target.type === "Parallel") {
      return { type: "Parallel", value: [...target.value, newEl] };
    }
    return { type: "Parallel", value: [target, newEl] };
  });
  return normalizeAst(updated ?? newEl);
}

/** Move a child node left (-1) or right (+1) within its immediate parent container. */
export function moveNodeInParent(
  root: CircuitNode,
  path: number[],
  delta: -1 | 1
): CircuitNode {
  if (path.length === 0) return root;
  const parentPath = path.slice(0, -1);
  const childIdx = path[path.length - 1];
  const updated = updateAtPath(root, parentPath, (parent) => {
    if (parent.type === "Element") return parent;
    const targetIdx = childIdx + delta;
    if (targetIdx < 0 || targetIdx >= parent.value.length) return parent;
    const arr = [...parent.value];
    const tmp = arr[childIdx];
    arr[childIdx] = arr[targetIdx];
    arr[targetIdx] = tmp;
    return { type: parent.type, value: arr };
  });
  return normalizeAst(updated ?? root);
}

/** Delete node at `path` (preserves a fallback `R0` if the entire tree would become empty). */
export function deleteNodeAtPath(root: CircuitNode, path: number[]): CircuitNode {
  const updated = updateAtPath(root, path, () => null);
  return normalizeAst(
    updated ?? { type: "Element", value: { label: "R0", kind: "R" } }
  );
}
