"""The deprecated ``cognivex`` import name keeps working after the rebrand."""

import importlib
import os
import sys
import unittest
import warnings

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

import persistora  # noqa: E402


class LegacyAliasTest(unittest.TestCase):
    def _import_cognivex(self):
        sys.modules.pop("cognivex", None)
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            mod = importlib.import_module("cognivex")
        return mod, caught

    def test_old_names_are_the_new_classes(self):
        mod, _ = self._import_cognivex()
        self.assertIs(mod.Cognivex, persistora.Persistora)
        self.assertIs(mod.CognivexError, persistora.PersistoraError)
        self.assertIs(mod.Persistora, persistora.Persistora)
        self.assertEqual(mod.MEMORY_TYPES, persistora.MEMORY_TYPES)
        self.assertEqual(mod.__version__, persistora.__version__)

    def test_import_warns_deprecation(self):
        _, caught = self._import_cognivex()
        self.assertTrue(
            any(issubclass(w.category, DeprecationWarning) and "persistora" in str(w.message)
                for w in caught),
            [str(w.message) for w in caught],
        )

    def test_old_client_constructs(self):
        mod, _ = self._import_cognivex()
        client = mod.Cognivex("http://127.0.0.1:9", api_key="cvx_" + "0" * 64)
        self.assertIsInstance(client, persistora.Persistora)


if __name__ == "__main__":
    unittest.main()
