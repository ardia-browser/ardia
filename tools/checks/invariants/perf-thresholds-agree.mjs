import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const RUST_TRACE = "crates/app/src/control_ops/trace.rs";
const CLI_PERF = "plugins/cli/ts/src/browse/capture/perf.ts";
const FIELD_FORMATTERS = ["ardiaFieldLines", "cruxLines"];
const CALLBACK_ITERATORS = new Set(["forEach", "map", "flatMap"]);

const rustThresholds = (source) => {
  const entries = [...source.matchAll(/\bconst ([A-Z]{3,4}): \(f64, f64\) = \(([\d.]+),\s*([\d.]+)\);/g)];
  assert.ok(entries.length >= 6, `${RUST_TRACE}: expected at least 6 metric threshold constants, found ${entries.length}`);
  const out = {};
  for (const [, name, good, poor] of entries) {
    assert.equal(Object.hasOwn(out, name), false, `${RUST_TRACE} declares ${name} twice`);
    out[name] = [Number(good), Number(poor)];
  }
  return out;
};

const cliThresholds = (source) => {
  const block = /\bconst THRESHOLDS[^=]*=\s*\{([\s\S]*?)\n\};/.exec(source);
  assert.ok(block, `${CLI_PERF} no longer declares THRESHOLDS`);
  const entries = [...block[1].matchAll(/\b([A-Z]{3,4}):\s*\[([\d.]+),\s*([\d.]+)\]/g)];
  assert.ok(entries.length >= 6, `${CLI_PERF}: expected at least 6 entries in THRESHOLDS, found ${entries.length}`);
  const out = {};
  for (const [, name, good, poor] of entries) {
    assert.equal(Object.hasOwn(out, name), false, `${CLI_PERF} lists ${name} twice in THRESHOLDS`);
    const pair = [Number(good), Number(poor)];
    assert.ok(Number.isFinite(pair[0]) && Number.isFinite(pair[1]) && pair[0] > 0 && pair[0] < pair[1], `${CLI_PERF}: invalid THRESHOLDS entry for ${name}`);
    out[name] = pair;
  }
  return out;
};

const labelsIn = (source, pattern, entryPattern, minCount, description) => {
  const block = pattern.exec(source);
  assert.ok(block, `${CLI_PERF} no longer declares ${description}`);
  const labels = [...block[1].matchAll(entryPattern)].map((match) => match[1]);
  assert.ok(labels.length >= minCount, `${CLI_PERF}: expected at least ${minCount} labels in ${description}, found ${labels.length}`);
  return labels;
};

const unwrap = (node) => {
  let current = node;
  while (
    current &&
    (ts.isParenthesizedExpression(current) ||
      ts.isNonNullExpression(current) ||
      ts.isAsExpression(current) ||
      ts.isSatisfiesExpression?.(current) ||
      ts.isTypeAssertionExpression?.(current))
  ) {
    current = current.expression;
  }
  return current;
};

const staticString = (node) => {
  const expr = unwrap(node);
  return expr && (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) ? expr.text : null;
};

const visit = (node, fn) => {
  fn(node);
  ts.forEachChild(node, (child) => visit(child, fn));
};

const bindingNames = (name, out) => {
  if (ts.isIdentifier(name)) out.push(name.text);
  else if (ts.isObjectBindingPattern(name) || ts.isArrayBindingPattern(name)) {
    for (const element of name.elements) {
      if (ts.isBindingElement(element)) bindingNames(element.name, out);
    }
  }
};

const containsRateCall = (node) => {
  let found = false;
  visit(node, (child) => {
    if (found || !ts.isCallExpression(child)) return;
    const callee = unwrap(child.expression);
    if (callee && ts.isIdentifier(callee) && callee.text === "rate") found = true;
  });
  return found;
};

const fieldMetricsInfo = (sf) => {
  for (const statement of sf.statements) {
    if (!ts.isVariableStatement(statement) || (statement.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of statement.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || decl.name.text !== "FIELD_METRICS") continue;
      const init = unwrap(decl.initializer);
      if (!init || !ts.isArrayLiteralExpression(init)) return null;
      const keys = new Set();
      const labels = new Set();
      let count = 0;
      let hasTtfb = false;
      for (const item of init.elements) {
        const tuple = unwrap(item);
        if (!tuple || !ts.isArrayLiteralExpression(tuple) || tuple.elements.length !== 3) return null;
        const key = staticString(tuple.elements[0]);
        const label = staticString(tuple.elements[1]);
        const unit = staticString(tuple.elements[2]);
        if (key === null || label === null || unit === null) return null;
        keys.add(key);
        labels.add(label);
        count++;
        if (key === "experimental_time_to_first_byte" && label === "TTFB" && unit === "ms") hasTtfb = true;
      }
      return { keys, labels, count, hasTtfb };
    }
  }
  return null;
};

const sharedFieldMetricsProblems = (source) => {
  const sf = ts.createSourceFile(CLI_PERF, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const info = fieldMetricsInfo(sf);
  if (!info) return [`${CLI_PERF} must declare top-level const FIELD_METRICS as a literal 3-tuple array`];
  if (info.count < 5) problems.push(`${CLI_PERF}: FIELD_METRICS must contain at least 5 entries, found ${info.count}`);
  if (!info.hasTtfb) problems.push(`${CLI_PERF}: FIELD_METRICS must include ["experimental_time_to_first_byte", "TTFB", "ms"]`);

  const functions = new Map();
  for (const statement of sf.statements) {
    if (ts.isFunctionDeclaration(statement) && statement.name && statement.body) functions.set(statement.name.text, statement);
  }

  for (const name of FIELD_FORMATTERS) {
    const fn = functions.get(name);
    if (!fn) {
      problems.push(`${CLI_PERF} must declare top-level function ${name}`);
      continue;
    }
    const bound = [];
    for (const param of fn.parameters) bindingNames(param.name, bound);
    if (bound.includes("FIELD_METRICS")) problems.push(`${name} must not shadow FIELD_METRICS with a parameter`);

    let iteratesAndRates = false;
    visit(fn.body, (node) => {
      if (ts.isVariableDeclaration(node)) {
        const names = [];
        bindingNames(node.name, names);
        if (names.includes("FIELD_METRICS")) problems.push(`${name} must not shadow FIELD_METRICS`);
      }
      const lit = staticString(node);
      if (lit !== null && (info.keys.has(lit) || info.labels.has(lit))) {
        problems.push(`${name} must not hardcode field metric "${lit}"`);
      }
      if (ts.isForOfStatement(node)) {
        const target = unwrap(node.expression);
        if (!target || !ts.isIdentifier(target) || target.text !== "FIELD_METRICS") {
          problems.push(`${name} for..of loop must iterate FIELD_METRICS directly`);
        } else if (containsRateCall(node.statement)) {
          iteratesAndRates = true;
        }
      }
      if (ts.isCallExpression(node) && node.arguments.length > 0) {
        const callee = unwrap(node.expression);
        if (callee && ts.isPropertyAccessExpression(callee) && CALLBACK_ITERATORS.has(callee.name.text)) {
          const receiver = unwrap(callee.expression);
          if (receiver && ts.isIdentifier(receiver) && receiver.text === "FIELD_METRICS" && containsRateCall(node.arguments[0])) {
            iteratesAndRates = true;
          }
        }
      }
    });
    if (!iteratesAndRates) problems.push(`${name} must iterate FIELD_METRICS directly and call rate`);
  }
  return problems;
};

test("CLI performance thresholds match desktop trace.rs and cover every rated metric (#20418, #20709)", () => {
  const rust = rustThresholds(read(RUST_TRACE));
  const cliSource = read(CLI_PERF);
  const cli = cliThresholds(cliSource);
  assert.deepEqual(cli, rust, `THRESHOLDS in ${CLI_PERF} must match the metric threshold constants in ${RUST_TRACE}`);
  const fieldLabels = labelsIn(cliSource, /\bconst FIELD_METRICS[^=]*=\s*\[([\s\S]*?)\n\];/, /\[\s*"[^"]+"\s*,\s*"([A-Z]+)"\s*,\s*"[^"]*"\s*\]/g, 5, "FIELD_METRICS");
  const perfLabels = labelsIn(cliSource, /\bconst PERF_METRICS[^=]*=\s*\[([\s\S]*?)\n\];/, /\[\s*"[^"]+"\s*,\s*"([A-Z]+)"\s*\]/g, 6, "PERF_METRICS");
  for (const label of [...fieldLabels, ...perfLabels]) {
    assert.ok(Object.hasOwn(cli, label), `${CLI_PERF} rates ${label} without an entry in THRESHOLDS`);
  }
  assert.match(cliSource, /Object\.hasOwn\(\s*THRESHOLDS\s*,/, `${CLI_PERF} guards THRESHOLDS lookups with Object.hasOwn`);
  assert.deepEqual(sharedFieldMetricsProblems(cliSource), []);
});

const FIELD_METRICS_FIXTURE = `export const FIELD_METRICS: readonly (readonly [string, MetricName, Metric["unit"]])[] = [
  ["largest_contentful_paint", "LCP", "ms"],
  ["interaction_to_next_paint", "INP", "ms"],
  ["cumulative_layout_shift", "CLS", ""],
  ["first_contentful_paint", "FCP", "ms"],
  ["experimental_time_to_first_byte", "TTFB", "ms"],
];

export function ardiaFieldLines(field: Record<string, unknown>): string[] {
  if (field["found"] === false) return ["field data: none for this origin"];
  const metrics = record(field["metrics"]);
  const parts: string[] = [];
  for (const [key, label, unit] of FIELD_METRICS) {
    const item = record(metrics[key]);
    const p75 = typeof item["p75"] === "string" ? Number(item["p75"]) : item["p75"];
    if (typeof p75 !== "number" || !Number.isFinite(p75)) continue;
    const shown = unit === "ms" ? \`\${Math.round(p75).toLocaleString("en-US")} ms\` : String(p75);
    parts.push(\`\${label} p75 \${shown} (\${rate(label, p75)}; \${share(item["good"])} good, \${share(item["poor"])} poor)\`);
  }
  return parts.length > 0 ? [\`field data (28 days, real users): \${parts.join("  ")}\`] : ["field data: none for this origin"];
}

export function cruxLines(answer: Record<string, unknown>): string[] {
  const metrics = record(record(answer["record"])["metrics"]);
  const parts: string[] = [];
  for (const [key, label, unit] of FIELD_METRICS) {
    const p75 = record(record(metrics[key])["percentiles"])["p75"];
    if (p75 === undefined || p75 === null) continue;
    const value = Number(p75);
    if (!Number.isFinite(value)) continue;
    parts.push(\`\${label} p75 \${unit === "ms" ? \`\${Math.round(value).toLocaleString("en-US")} ms\` : value} (\${rate(label, value)})\`);
  }
  return parts.length > 0 ? [\`field data (28 days, real users): \${parts.join("  ")}\`] : ["field data: none for this origin"];
}
`;

test("field metrics iteration invariant rejects drifted copies and accepts direct FIELD_METRICS refactors (#20709)", () => {
  assert.deepEqual(sharedFieldMetricsProblems(FIELD_METRICS_FIXTURE), []);

  const cruxHeader = `export function cruxLines(answer: Record<string, unknown>): string[] {\n  const metrics = record(record(answer["record"])["metrics"]);\n  const parts: string[] = [];\n  for (const [key, label, unit] of FIELD_METRICS) {`;
  const cruxBlock = `export function cruxLines(answer: Record<string, unknown>): string[] {
  const metrics = record(record(answer["record"])["metrics"]);
  const parts: string[] = [];
  for (const [key, label, unit] of FIELD_METRICS) {
    const p75 = record(record(metrics[key])["percentiles"])["p75"];
    if (p75 === undefined || p75 === null) continue;
    const value = Number(p75);
    if (!Number.isFinite(value)) continue;
    parts.push(\`\${label} p75 \${unit === "ms" ? \`\${Math.round(value).toLocaleString("en-US")} ms\` : value} (\${rate(label, value)})\`);
  }
  return parts.length > 0 ? [\`field data (28 days, real users): \${parts.join("  ")}\`] : ["field data: none for this origin"];
}`;
  const cruxPush = "parts.push(`${label} p75 ${unit === \"ms\" ? `${Math.round(value).toLocaleString(\"en-US\")} ms` : value} (${rate(label, value)})`);";
  const ttfbRow = '  ["experimental_time_to_first_byte", "TTFB", "ms"],\n';

  const mutations = [
    [
      cruxHeader,
      `export function cruxLines(answer: Record<string, unknown>): string[] {
  const metrics = record(record(answer["record"])["metrics"]);
  const names: readonly (readonly [string, MetricName, Metric["unit"]])[] = [
    ["largest_contentful_paint", "LCP", "ms"],
    ["interaction_to_next_paint", "INP", "ms"],
    ["cumulative_layout_shift", "CLS", ""],
    ["first_contentful_paint", "FCP", "ms"],
  ];
  const parts: string[] = [];
  for (const [key, label, unit] of names) {`,
    ],
    [cruxHeader, cruxHeader.replace("of FIELD_METRICS)", "of FIELD_METRICS.slice(0, 4))")],
    [cruxHeader, cruxHeader.replace("of FIELD_METRICS)", 'of FIELD_METRICS.filter(([, label]) => label !== "TTFB"))')],
    [cruxHeader, `${cruxHeader}\n    if (label === "TTFB") continue;`],
    [cruxHeader, `${cruxHeader}\n    if (key === "experimental_time_to_first_byte") continue;`],
    [
      cruxHeader,
      `export function cruxLines(answer: Record<string, unknown>): string[] {
  const metrics = record(record(answer["record"])["metrics"]);
  const FIELD_METRICS: readonly (readonly [string, MetricName, Metric["unit"]])[] = [];
  const parts: string[] = [];
  for (const [key, label, unit] of FIELD_METRICS) {`,
    ],
    [cruxPush, "parts.push(`${label} p75 ${value}`);"],
    [ttfbRow, ""],
    [cruxBlock, ""],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(FIELD_METRICS_FIXTURE.includes(target), `expected target in FIELD_METRICS_FIXTURE: ${target}`);
    const mutated = FIELD_METRICS_FIXTURE.replace(target, replacement);
    assert.notEqual(mutated, FIELD_METRICS_FIXTURE);
    assert.ok(sharedFieldMetricsProblems(mutated).length > 0, `expected invariant failure for mutation: ${replacement || target}`);
  }

  const refactors = [
    [
      cruxHeader,
      `export function cruxLines(answer: Record<string, unknown>): string[] {
  const metrics = record(record(answer["record"])["metrics"]);
  const parts: string[] = [];
  for (const entry of FIELD_METRICS) {
    const [key, label, unit] = entry;`,
    ],
    [
      cruxBlock,
      `export function cruxLines(answer: Record<string, unknown>): string[] {
  const metrics = record(record(answer["record"])["metrics"]);
  const parts: string[] = [];
  FIELD_METRICS.forEach(([key, label, unit]) => {
    const p75 = record(record(metrics[key])["percentiles"])["p75"];
    if (p75 === undefined || p75 === null) return;
    const value = Number(p75);
    if (!Number.isFinite(value)) return;
    parts.push(\`\${label} p75 \${unit === "ms" ? \`\${Math.round(value).toLocaleString("en-US")} ms\` : value} (\${rate(label, value)})\`);
  });
  return parts.length > 0 ? [\`field data (28 days, real users): \${parts.join("  ")}\`] : ["field data: none for this origin"];
}`,
    ],
  ];

  for (const [target, replacement] of refactors) {
    assert.ok(FIELD_METRICS_FIXTURE.includes(target), `expected target in FIELD_METRICS_FIXTURE: ${target}`);
    const refactored = FIELD_METRICS_FIXTURE.replace(target, replacement);
    assert.deepEqual(sharedFieldMetricsProblems(refactored), [], `expected valid refactor to pass: ${replacement}`);
  }
});
