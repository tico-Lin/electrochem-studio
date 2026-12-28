/// <reference types="vite/client" />
import { describe, expect, it } from "vitest";

const RUST_SOURCES = import.meta.glob("../../src-tauri/src/**/*.rs", {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

const TS_SOURCES = import.meta.glob(["../**/*.ts", "../**/*.tsx", "!../**/__tests__/**"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

interface RustParamSpec {
  rustName: string;
  expectedKey: string;
  type: string;
  optional: boolean;
}

interface RustCommandSpec {
  name: string;
  file: string;
  snakeCase: boolean;
  params: Record<string, RustParamSpec>;
}

function snakeToCamel(name: string): string {
  const parts = name.split("_");
  return (
    parts[0] +
    parts
      .slice(1)
      .map((p) => (p.length > 0 ? p[0].toUpperCase() + p.slice(1) : ""))
      .join("")
  );
}

function splitTopLevelCommas(raw: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let cur = "";
  for (const ch of raw) {
    if (ch === "<" || ch === "(" || ch === "[" || ch === "{") depth++;
    else if (ch === ">" || ch === ")" || ch === "]" || ch === "}") depth--;
    if (ch === "," && depth === 0) {
      if (cur.trim()) out.push(cur.trim());
      cur = "";
    } else {
      cur += ch;
    }
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

function parseRustCommands(): {
  commands: Map<string, RustCommandSpec>;
  registered: Set<string>;
} {
  const commands = new Map<string, RustCommandSpec>();
  const cmdRegex =
    /#\[tauri::command(?:\(([^)]*)\))?\]\s*(?:#\[[^\]]*\]\s*)*pub\s+(?:async\s+)?fn\s+([a-zA-Z0-9_]+)\s*\(([^)]*)\)/g;

  for (const [file, text] of Object.entries(RUST_SOURCES)) {
    let m: RegExpExecArray | null;
    cmdRegex.lastIndex = 0;
    while ((m = cmdRegex.exec(text)) !== null) {
      const attr = m[1] ?? "";
      const fnName = m[2];
      const argsRaw = m[3];
      const snakeCase = /rename_all\s*=\s*"snake_case"/.test(attr);
      const params: Record<string, RustParamSpec> = {};

      for (const param of splitTopLevelCommas(argsRaw)) {
        const colonIdx = param.indexOf(":");
        if (colonIdx === -1) continue;
        const rustName = param.slice(0, colonIdx).trim().replace(/^mut\s+/, "").trim();
        const type = param.slice(colonIdx + 1).trim();

        // Skip Tauri framework-injected arguments
        if (
          type.includes("State<") ||
          type.includes("AppHandle") ||
          type.includes("tauri::Window") ||
          type.includes("WebviewWindow") ||
          type.includes("tauri::Webview")
        ) {
          continue;
        }

        const expectedKey = snakeCase ? rustName : snakeToCamel(rustName);
        params[expectedKey] = {
          rustName,
          expectedKey,
          type,
          optional: type.startsWith("Option<"),
        };
      }

      commands.set(fnName, {
        name: fnName,
        file,
        snakeCase,
        params,
      });
    }
  }

  const libEntry = Object.entries(RUST_SOURCES).find(([f]) => f.endsWith("/lib.rs"));
  const registered = new Set<string>();
  if (libEntry) {
    const handlerMatch = libEntry[1].match(/generate_handler!\[([\s\S]*?)\]/);
    if (handlerMatch) {
      const regRegex = /tauri_commands::([a-zA-Z0-9_]+)/g;
      let rm: RegExpExecArray | null;
      while ((rm = regRegex.exec(handlerMatch[1])) !== null) {
        registered.add(rm[1]);
      }
    }
  }

  return { commands, registered };
}

function extractBalancedBraceBody(text: string, startBraceIdx: number): string {
  let depth = 0;
  for (let i = startBraceIdx; i < text.length; i++) {
    const ch = text[i];
    if (ch === "{") depth++;
    else if (ch === "}") {
      depth--;
      if (depth === 0) return text.slice(startBraceIdx + 1, i);
    }
  }
  throw new Error(`Unbalanced brace starting at offset ${startBraceIdx}`);
}

describe("Tauri v2 IPC Command & Argument Case Contract", () => {
  it("matches every invoke() command name and camelCase/snake_case parameter key against Rust #[tauri::command]", () => {
    const { commands, registered } = parseRustCommands();

    // Ensure parser discovers every registered command (never silently skips)
    expect(registered.size).toBeGreaterThanOrEqual(70);
    const unregisteredDefs = [...commands.keys()].filter((name) => !registered.has(name));
    const missingDefs = [...registered].filter((name) => !commands.has(name));
    expect(missingDefs, "Commands in generate_handler! missing #[tauri::command] def").toEqual([]);
    expect(unregisteredDefs, "Defined #[tauri::command] missing from generate_handler!").toEqual([]);

    const invokeRegex = /\binvoke(?:<[^>]*>)?\(\s*"([a-zA-Z0-9_]+)"\s*(,\s*\{)?/g;
    const errors: string[] = [];
    let totalChecked = 0;

    for (const [file, text] of Object.entries(TS_SOURCES)) {
      let m: RegExpExecArray | null;
      invokeRegex.lastIndex = 0;
      while ((m = invokeRegex.exec(text)) !== null) {
        const cmdName = m[1];
        const hasObj = Boolean(m[2]);
        const lineNo = text.slice(0, m.index).split("\n").length;
        totalChecked++;

        if (!registered.has(cmdName)) {
          errors.push(`${file}:${lineNo} ${cmdName}: not registered in generate_handler![]`);
          continue;
        }
        const spec = commands.get(cmdName);
        if (!spec) {
          errors.push(`${file}:${lineNo} ${cmdName}: missing Rust command definition`);
          continue;
        }

        const passedKeys = new Set<string>();
        if (hasObj) {
          const braceIdx = m.index + m[0].length - 1;
          const body = extractBalancedBraceBody(text, braceIdx);
          for (const rawEntry of splitTopLevelCommas(body)) {
            const entry = rawEntry.replace(/^\/\/[^\n]*\n\s*/g, "").trim();
            if (!entry) continue;
            const km = entry.match(/^([a-zA-Z0-9_]+)\s*(?::|$)/);
            if (!km) {
              errors.push(`${file}:${lineNo} ${cmdName}: could not parse arg entry ${JSON.stringify(entry)}`);
              continue;
            }
            passedKeys.add(km[1]);
          }
        }

        const expectedKeys = new Set(Object.keys(spec.params));
        const requiredKeys = Object.values(spec.params)
          .filter((p) => !p.optional)
          .map((p) => p.expectedKey);

        const extraKeys = [...passedKeys].filter((k) => !expectedKeys.has(k)).sort();
        const missingRequired = requiredKeys.filter((k) => !passedKeys.has(k)).sort();

        if (extraKeys.length > 0 || missingRequired.length > 0) {
          errors.push(
            `${file}:${lineNo} ${cmdName} (rename_all=${spec.snakeCase ? "snake_case" : "camelCase"}):\n` +
              `  passed=[${[...passedKeys].sort().join(", ")}]\n` +
              `  expected=[${[...expectedKeys].sort().join(", ")}]\n` +
              `  extra=[${extraKeys.join(", ")}], missingRequired=[${missingRequired.join(", ")}]`
          );
        }
      }
    }

    expect(totalChecked).toBeGreaterThanOrEqual(70);
    expect(errors, errors.join("\n")).toEqual([]);
  });
});
