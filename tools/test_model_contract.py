"""Optional models must be explicit, verifiable and safe to redistribute."""
from pathlib import Path
import json,tempfile,unittest,zipfile
from model_contract import MODEL,CONTRACT,optional_files,validate_contract
from install_hmi_seg import install

ROOT=Path(__file__).resolve().parents[1]

class ContractTests(unittest.TestCase):
    def fixture(self,directory,redistributable=False):
        source=ROOT/'tests/fixtures'
        data=json.loads((source/'hmi_canvas_seg_synthetic.json').read_text(encoding='utf-8'))
        data['model_file']=MODEL;data['redistributable']=redistributable
        (directory/MODEL).write_bytes((source/'hmi_canvas_seg_synthetic.onnx').read_bytes())
        (directory/CONTRACT).write_text(json.dumps(data),encoding='utf-8')
        return data

    def test_local_use_does_not_authorize_distribution(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory=Path(tmp);data=self.fixture(directory)
            self.assertEqual(len(optional_files(directory)),2)
            self.assertEqual(optional_files(directory,redistribution=True),[])
            data['redistributable']=True
            (directory/CONTRACT).write_text(json.dumps(data),encoding='utf-8')
            self.assertEqual(len(optional_files(directory,redistribution=True)),2)

    def test_checksum_mismatch_and_incomplete_pairs_are_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory=Path(tmp);self.fixture(directory)
            (directory/MODEL).write_bytes(b'not the authorized model')
            with self.assertRaises(ValueError):optional_files(directory)
            (directory/MODEL).unlink()
            with self.assertRaises(ValueError):optional_files(directory)

    def test_static_classes_cannot_request_destructive_actions(self):
        data=json.loads((ROOT/'tests/fixtures/hmi_canvas_seg_synthetic.json').read_text(encoding='utf-8'))
        data['model_file']=MODEL;data['classes'][1]['action']='remove_value'
        with self.assertRaises(ValueError):validate_contract(json.dumps(data).encode())

    def test_invalid_bundle_does_not_replace_the_existing_pair(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory=Path(tmp);self.fixture(directory)
            previous=(directory/MODEL).read_bytes()
            bundle=directory/'invalid.zip'
            with zipfile.ZipFile(bundle,'w') as archive:
                archive.writestr(MODEL,b'wrong')
                archive.write(directory/CONTRACT,CONTRACT)
            with self.assertRaises(ValueError):install(bundle,directory)
            self.assertEqual((directory/MODEL).read_bytes(),previous)

if __name__=='__main__':unittest.main()
