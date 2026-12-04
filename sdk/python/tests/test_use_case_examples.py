"""Offline checks of the use-case demos in examples/use-cases (no server needed).

The demos themselves run against a real server in CI (`live clients` job). These tests
only make sure they import cleanly with the stdlib SDK and parse their arguments.
"""

import contextlib
import importlib.util
import io
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

EXAMPLES = os.path.join(os.path.dirname(__file__), "..", "..", "..", "examples", "use-cases")
DEMOS = ("customer_support", "devops_sre", "enterprise_multi_agent", "cybersecurity_ir",
         "coding_assistant", "enterprise_knowledge")


def load(name):
    spec = importlib.util.spec_from_file_location(f"use_case_{name}", os.path.join(EXAMPLES, f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class UseCaseDemoTests(unittest.TestCase):
    def test_demos_import_and_expose_main(self):
        for name in DEMOS:
            with self.subTest(demo=name):
                m = load(name)
                self.assertTrue(callable(m.main))
                self.assertIn("SYNTHETIC", m.__doc__)

    def test_single_phase_demos_take_no_arguments(self):
        for name in ("customer_support", "devops_sre", "cybersecurity_ir", "coding_assistant",
                     "enterprise_knowledge"):
            with self.subTest(demo=name):
                m = load(name)
                m.parse_args([])
                with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                    m.parse_args(["--phase", "write"])

    def test_enterprise_phases(self):
        m = load("enterprise_multi_agent")
        self.assertEqual(m.parse_args([]).phase, "all")
        self.assertEqual(m.parse_args(["--phase", "write"]).phase, "write")
        args = m.parse_args(["--phase", "verify", "--state", "x.json"])
        self.assertEqual((args.phase, args.state), ("verify", "x.json"))
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            m.parse_args(["--phase", "restart"])

    def test_check_exits_non_zero_on_mismatch(self):
        m = load("devops_sre")
        with self.assertRaises(SystemExit) as cm, contextlib.redirect_stdout(io.StringIO()):
            m.check(False, "expected failure (test)")
        self.assertEqual(cm.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
