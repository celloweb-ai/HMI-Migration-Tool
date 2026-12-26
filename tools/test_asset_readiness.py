from pathlib import Path
import hashlib
import json
import tempfile
import time
import unittest
from unittest.mock import patch

from asset_readiness import wait_for_assets


class AssetReadinessTests(unittest.TestCase):
    def fixture(self, root):
        path = root/'model.onnx'; path.write_bytes(b'unit test asset')
        (root/'manifest.json').write_text(json.dumps({'assets': [
            {'name':path.name, 'sha256':hashlib.sha256(path.read_bytes()).hexdigest()}]}))
        return path

    def test_modified_asset_is_not_accepted_as_ready(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); path = self.fixture(root)
            path.write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'asset changed'):
                wait_for_assets(root, stable_seconds=.01, timeout=.1, interval=.002)

    def test_change_during_settling_is_detected_by_second_hash(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); path = self.fixture(root)
            sleep = time.sleep
            def mutate(seconds):
                path.write_bytes(b'changed during settling')
                sleep(seconds)
            with patch('asset_readiness.time.sleep', side_effect=mutate), patch('asset_readiness.signature', return_value=(1,2,3)):
                with self.assertRaisesRegex(ValueError, 'asset changed'):
                    wait_for_assets(root, stable_seconds=.01, timeout=.1, interval=.002)

    def test_unstable_inputs_time_out_and_stable_inputs_pass(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); self.fixture(root)
            with patch('asset_readiness.signature', side_effect=lambda p: time.monotonic()):
                with self.assertRaises(TimeoutError):
                    wait_for_assets(root, stable_seconds=.01, timeout=.03, interval=.002)
            result = wait_for_assets(root, stable_seconds=.01, timeout=.1, interval=.002)
            self.assertTrue(result['passed']); self.assertEqual(result['assets'],1)
