"""Regression checks for the publication gate and import-safe packaging."""
import importlib.util
from pathlib import Path
import unittest
from check_neutrality import blocked_text

class NeutralityTests(unittest.TestCase):
    def test_fingerprints_detect_identifiers_without_publishing_them(self):
        forbidden=bytes.fromhex('75617275').decode()
        self.assertTrue(blocked_text(forbidden))
        self.assertTrue(blocked_text(forbidden.upper()+'_model.onnx'))
        self.assertFalse(blocked_text('HMI Migration Tool / PI Vision / Experion'))

    def test_packager_import_does_not_execute_a_build(self):
        import subprocess
        from unittest.mock import patch
        path=Path(__file__).parent/'package.py'
        spec=importlib.util.spec_from_file_location('neutral_packager',path)
        module=importlib.util.module_from_spec(spec)
        with patch.object(subprocess,'run',side_effect=AssertionError('Build during import')):
            spec.loader.exec_module(module)

if __name__=='__main__':unittest.main()
