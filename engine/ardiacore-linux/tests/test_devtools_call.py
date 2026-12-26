import re
import unittest
from support import DESKTOP, LINUX, REPO, inline_body as body


def top_body(source, signature):
    start = source.index(signature)
    return source[start:source.index('\n}\n', start)]


def rust_fn_body(source, signature):
    start = source.index(signature)
    indent = start - source.rfind('\n', 0, start) - 1
    end = source.index(f'\n{" " * indent}}}\n', start)
    return source[start:end]


def match_one(pattern, text, label):
    found = re.search(pattern, text, re.S)
    if found is None:
        raise AssertionError(f'missing {label}')
    return found.group(1)


def app_devtools_contract(wire_source):
    call = rust_fn_body(wire_source, 'fn devtools_call(')
    payload = match_one(r'serde_json::json!\(\{(.*?)\}\)', call, 'devtools_call payload')
    if 'decode_devtools_result(answer, desktop)' not in call:
        raise AssertionError('devtools_call does not decode replies with decode_devtools_result')
    op = match_one(r'"op"\s*:\s*"([^"]+)"', payload, 'op')
    method = match_one(r'"([^"]+)"\s*:\s*method\b', payload, 'method')
    params = match_one(r'"([^"]+)"\s*:\s*params\b', payload, 'params')
    timeout = match_one(r'"([^"]+)"\s*:\s*timeout\.as_secs_f64\(\)', payload, 'timeout')
    keys = set(re.findall(r'"([^"]+)"\s*:', payload))
    decode = rust_fn_body(wire_source, 'pub(crate) fn decode_devtools_result(')
    desktop_branch = decode.split('} else {', 1)[0]
    result = match_one(r'answer\s*\.get\("([^"]+)"\)', desktop_branch, 'result')
    return {
        'op': op,
        'method': method,
        'params': params,
        'timeout': timeout,
        'keys': keys - {'op'},
        'result': result,
    }


def engine_devtools_contract(tab_calls_source):
    shared_op = top_body(tab_calls_source, 'bool DispatchDesktopTabOp(')
    op = match_one(
        r'if \(op == "([^"]+)"\) \{\s*CallTabDevTools\(contents, args, reply\);\s*return true;',
        shared_op,
        'DispatchDesktopTabOp devToolsCall',
    )
    call = top_body(tab_calls_source, 'void CallTabDevTools(')
    method = match_one(r'StringArg\(args,\s*"([^"]+)"\)', call, 'method')
    params = match_one(r'args\.FindDict\("([^"]+)"\)', call, 'params')
    timeout = match_one(r'args\.FindDouble\("([^"]+)"\)', call, 'timeout')
    result = match_one(r'answer\.Set\("([^"]+)",\s*std::move\(\*result\)\)', call, 'result')
    return {
        'op': op,
        'method': method,
        'params': params,
        'timeout': timeout,
        'keys': {method, params, timeout},
        'result': result,
    }


class DevToolsCallTests(unittest.TestCase):
    def setUp(self):
        self.host = (LINUX / 'ac_linux_app_host.cc').read_text()
        self.tab_calls = (DESKTOP / 'ac_desktop_tab_calls.cc').read_text()
        self.wire_engine = (REPO / 'crates/ardia-engine/src/wire_engine.rs').read_text()

    def test_a_linux_tab_op_runs_the_devtools_call_and_answers_its_result(self):
        tab_op = body(self.host, 'void DispatchTabOp(')
        self.assertIn('ardia::desktop::DispatchDesktopTabOp(', tab_op)
        shared_op = top_body(self.tab_calls, 'bool DispatchDesktopTabOp(')
        self.assertRegex(shared_op, r'if \(op == "devToolsCall"\) \{\s*CallTabDevTools\(contents, args, reply\);'
                                    r'\s*return true;')
        call = top_body(self.tab_calls, 'void CallTabDevTools(')
        for check in ('StringArg(args, "method")', 'args.FindDouble("timeoutSeconds")',
                      'args.FindDict("params")', 'ardia::CallDevTools(', 'base::Seconds(*timeout)',
                      'answer.Set("result", std::move(*result));', 'ErrorDict('):
            self.assertIn(check, call)
        self.assertIn('#include "chrome/browser/ardia/ac_devtools_call_shared.h"', self.tab_calls)

    def test_a_call_without_a_method_or_a_positive_timeout_is_refused_before_devtools(self):
        call = top_body(self.tab_calls, 'void CallTabDevTools(')
        guard = re.search(r'if \(method\.empty\(\) \|\| !timeout \|\| !std::isfinite\(\*timeout\) \|\|'
                          r'\s*\*timeout <= 0\.0\) \{', call)
        self.assertIsNotNone(guard)
        self.assertLess(guard.start(), call.index('ardia::CallDevTools('))

    def test_the_apps_devtools_call_request_and_reply_match_the_linux_engine(self):
        self.assertEqual(
            app_devtools_contract(self.wire_engine),
            engine_devtools_contract(self.tab_calls),
        )

    def test_renaming_any_devtools_call_field_on_one_side_breaks_the_contract(self):
        engine = engine_devtools_contract(self.tab_calls)
        for old, new in (
            ('"devToolsCall"', '"devToolsCommand"'),
            ('"method": method', '"command": method'),
            ('"params": params', '"arguments": params'),
            ('"timeoutSeconds": timeout.as_secs_f64()', '"timeoutMs": timeout.as_secs_f64()'),
            ('.get("result")', '.get("value")'),
        ):
            mutated = self.wire_engine.replace(old, new, 1)
            self.assertNotEqual(mutated, self.wire_engine, old)
            self.assertNotEqual(app_devtools_contract(mutated), engine, old)
        renamed_reply = self.tab_calls.replace('answer.Set("result",', 'answer.Set("value",', 1)
        self.assertNotEqual(
            app_devtools_contract(self.wire_engine),
            engine_devtools_contract(renamed_reply),
        )


if __name__ == '__main__':
    unittest.main()
