from pathlib import Path
import tempfile
import unittest
from package import publish_directory

class PublishTest(unittest.TestCase):
    def test_old_assets_cannot_leak_into_a_new_package_and_previous_tree_is_preserved(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            destination=root/'package';destination.mkdir()
            (destination/'stale.onnx').write_bytes(b'old model')
            staging=root/'staging';staging.mkdir()
            (staging/'app.exe').write_bytes(b'current build')
            publish_directory(staging,destination,root)
            self.assertEqual([p.name for p in destination.iterdir()],['app.exe'])
            backups=list((root/'previous-packages').glob('*/stale.onnx'))
            self.assertEqual(len(backups),1)
            self.assertEqual(backups[0].read_bytes(),b'old model')
            with self.assertRaises(ValueError): publish_directory(destination,root.parent/'outside',root)
