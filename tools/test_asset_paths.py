import unittest
from pathlib import Path
from asset_paths import relative_path

class AssetPathsTest(unittest.TestCase):
    def test_runtime_separation_does_not_allow_arbitrary_paths(self):
        self.assertEqual(relative_path({"name":"onnxruntime.dll"}),Path("onnxruntime.dll"))
        self.assertEqual(relative_path({"name":"onnxruntime.dll","directory":"directml"}),Path("directml/onnxruntime.dll"))
        for asset in [{"name":"../x"},{"name":"..\\x"},{"name":"x","directory":"../outside"},{"name":"x","directory":"C:/outside"}]:
            with self.assertRaises(ValueError): relative_path(asset)
