import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { astGrep } from "./ast-grep.mjs";

const KINDS = `array_expression arguments assignment_expression async_block await_expression base_field_initializer binary_expression block
  boolean_literal char_literal float_literal integer_literal raw_string_literal string_literal unit_expression
  break_expression call_expression captured_pattern closure_expression closure_parameters const_block continue_expression else_clause
  expression_statement field_expression field_identifier field_initializer field_initializer_list field_pattern for_expression function_item
  generic_function identifier if_expression impl_item index_expression label let_chain let_condition let_declaration loop_expression
  macro_invocation match_arm match_block match_expression match_pattern mut_pattern or_pattern parameter parameters parenthesized_expression
  range_expression ref_pattern reference_expression reference_pattern return_expression scoped_identifier self self_parameter
  shorthand_field_identifier shorthand_field_initializer slice_pattern struct_expression struct_pattern token_tree try_expression
  tuple_expression tuple_pattern tuple_struct_pattern type_arguments type_cast_expression unary_expression unsafe_block
  while_expression`.split(/\s+/);
const WRAPPERS = ["expression_statement", "match_pattern", "shorthand_field_initializer"];
const rules = KINDS.map((kind) => JSON.stringify({ id: kind, language: "rust", severity: "hint", rule: { kind } })).join("\n---\n");
const rank = ({ kind }) => (WRAPPERS.indexOf(kind) + 1 || WRAPPERS.length + 1);

export function rustTrees(sources) {
  const folder = mkdtempSync(join(tmpdir(), "rust-tree-"));
  try {
    const texts = sources.map((source) => source.replace(/[^\n\x20-\x7e]/g, " "));
    texts.forEach((text, at) => writeFileSync(join(folder, `${at}.rs`), text));
    const scan = spawnSync(astGrep(), ["scan", "--inline-rules", rules, "--json=stream", folder], { encoding: "utf8", maxBuffer: 1 << 30 });
    assert.equal(scan.status, 0, `ast-grep stopped (${scan.status}): ${scan.error ?? scan.stderr}`);
    const nodes = texts.map(() => []);
    for (const line of scan.stdout.split("\n").filter(Boolean)) {
      const { file, ruleId, range } = JSON.parse(line);
      nodes[Number(basename(file, ".rs"))].push({ kind: ruleId, start: range.byteOffset.start, end: range.byteOffset.end, line: range.start.line + 1, children: [] });
    }
    return texts.map((text, at) => {
      const root = { kind: "source_file", start: 0, end: text.length + 1, children: [] };
      const open = [root];
      for (const node of nodes[at].sort((a, b) => a.start - b.start || b.end - a.end || rank(a) - rank(b))) {
        while (open.at(-1).end < node.end || open.at(-1).end <= node.start) open.pop();
        node.parent = open.at(-1);
        node.text = text.slice(node.start, node.end);
        node.before = text.slice(node.parent.children.at(-1)?.end ?? node.parent.start, node.start);
        node.parent.children.push(node);
        open.push(node);
      }
      return root;
    });
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}
