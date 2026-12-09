#!/usr/bin/env python3
import json
import subprocess
import sys
from pathlib import Path

BUDGET = Path.home() / ".claude/skills/osc-math/scripts/osc_math_budget.py"
PLAN_CU = 50.0
RESERVE = 100.0


def run(args):
    return subprocess.run(args, capture_output=True, text=True)


def main():
    run(["colab-auto", "reap-untracked"])
    reply = run(["python3", str(BUDGET), "--json"])
    if reply.returncode != 0:
        print(reply.stderr[-500:])
        return 1
    budget = json.loads(reply.stdout)
    balances = budget.get("balances_cu", {})
    total = sum(balances.values())
    reserve = float(budget.get("reserve_per_account_cu", RESERVE))
    nightly = float(budget.get("nightly_budget_cu", 0))
    spendable = total - reserve
    ok = spendable >= PLAN_CU
    record = {
        "balances_cu": balances,
        "total_balance_cu": total,
        "reserve_per_account_cu": reserve,
        "spendable_cu": spendable,
        "nightly_budget_cu": nightly,
        "plan_cu": PLAN_CU,
        "accounts": budget.get("accounts", budget.get("account_order", [])),
        "sessions": run(["colab-auto", "ls"]).stdout[-2000:],
        "ok": ok,
    }
    Path("training/gpu").mkdir(parents=True, exist_ok=True)
    Path("training/gpu/budget.json").write_text(json.dumps(record, indent=2))
    print(json.dumps({"ok": ok, "total": total, "spendable": spendable, "nightly": nightly}))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
