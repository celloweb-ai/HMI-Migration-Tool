"""Host-side rejection tests; fixtures never install or execute an application."""
from pathlib import Path
import hashlib
import json
import tempfile
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET
import zipfile

from local_release import artifacts, check_zip, prepare, safe_relative, sandbox_configuration, verify_receipt


class LocalReleaseTests(unittest.TestCase):
    def package(self, root, version='0.0.1'):
        stem = f'HMI_Migration_Tool_{version}_Windows_x64'
        proof = dict(app='HMI Migration Tool', version=version, passed=True, checks=['unit-fixture'])
        files = {'HMI_Migration_Tool.exe': b'unit fixture; not a PE executable',
                 'HMI_Migration_Tool.ico': b'icon', 'LICENSE': b'test',
                 'self-test.json': json.dumps(proof).encode()}
        files['SHA256SUMS.txt'] = ''.join(
            hashlib.sha256(value).hexdigest() + '  ' + name + '\n'
            for name, value in files.items()).encode()
        archive = root / (stem + '_Portatil.zip')
        with zipfile.ZipFile(archive, 'w') as bundle:
            for name, value in files.items():
                bundle.writestr(stem + '/' + name, value)
        for suffix in ('.msi', '_Setup.exe'):
            (root / (stem + suffix)).write_bytes(b'not an executable; unit-test-only')
        for path in list(root.iterdir()):
            path.with_name(path.name + '.sha256').write_text(
                hashlib.sha256(path.read_bytes()).hexdigest() + '  ' + path.name + '\n')
        return archive

    def test_modified_installer_is_rejected_before_vm_preparation(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            self.package(root)
            (root / 'HMI_Migration_Tool_0.0.1_Windows_x64.msi').write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'checksum'):
                artifacts(root, '0.0.1')

    def test_archive_traversal_case_aliases_and_unhashed_files_are_rejected(self):
        for invalid in ('../escape', 'license', 'unhashed.txt'):
            with self.subTest(invalid=invalid), tempfile.TemporaryDirectory() as folder:
                archive = self.package(Path(folder))
                name = ('../escape' if invalid == '../escape' else
                        'HMI_Migration_Tool_0.0.1_Windows_x64/' + invalid)
                with zipfile.ZipFile(archive, 'a') as bundle:
                    bundle.writestr(name, b'invalid')
                with self.assertRaises(ValueError):
                    check_zip(archive, '0.0.1')
                self.assertFalse((Path(folder).parent / 'escape').exists())

    def test_windows_ambiguous_and_device_paths_are_refused(self):
        for name in ('a/../b', 'C:/outside', 'a\\b', 'a//b', 'a./b', 'a/NUL.txt', 'a/x:stream', 'a/?.txt'):
            with self.subTest(name=name), self.assertRaises(ValueError):
                safe_relative(name)

    def test_wrong_version_and_synthetic_acceptance_cannot_be_used(self):
        with tempfile.TemporaryDirectory() as folder:
            archive = self.package(Path(folder))
            with self.assertRaises(ValueError):
                check_zip(archive, '0.0.2')
            with zipfile.ZipFile(archive, 'r') as bundle:
                files = {m.filename: bundle.read(m) for m in bundle.infolist()}
            name = 'HMI_Migration_Tool_0.0.1_Windows_x64/self-test.json'
            proof = json.loads(files[name]); proof['fixture'] = True
            files[name] = json.dumps(proof).encode()
            prefix = 'HMI_Migration_Tool_0.0.1_Windows_x64/'
            files[prefix+'SHA256SUMS.txt'] = ''.join(hashlib.sha256(v).hexdigest()+'  '+n[len(prefix):]+'\n'
                for n,v in files.items() if not n.endswith('/SHA256SUMS.txt')).encode()
            with zipfile.ZipFile(archive, 'w') as bundle:
                for n,v in files.items(): bundle.writestr(n,v)
            with self.assertRaisesRegex(ValueError, 'acceptance'):
                check_zip(archive, '0.0.1')

    def test_only_minimal_input_and_output_folders_are_shared(self):
        xml = sandbox_configuration(Path('input & read only'), Path('results'))
        root = ET.fromstring(xml)
        self.assertEqual(root.findtext('Networking'), 'Disable')
        self.assertEqual(root.findtext('ClipboardRedirection'), 'Disable')
        folders = root.findall('MappedFolders/MappedFolder')
        self.assertEqual(len(folders), 2)
        self.assertEqual([f.findtext('ReadOnly') for f in folders], ['true', 'false'])
        self.assertIn('&amp;', xml)
        self.assertEqual(folders[0].findtext('SandboxFolder'), r'C:\HmiInput')

    def test_changed_manifest_and_other_vm_receipts_cannot_validate(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); packages = root/'packages'; packages.mkdir()
            self.package(packages)
            with patch('local_release.host_identity', return_value=('a'*64, 'unit-host')):
                session = prepare(packages, '0.0.1', root/'session', '1'*40)
            results = session/'results/complete.json'
            results.write_text(json.dumps(dict(schema=1, passed=True, run_id='wrong', version='0.0.1')))
            with self.assertRaisesRegex(ValueError, 'receipt'):
                verify_receipt(session)
            manifest = session/'input/vm-manifest.json'
            manifest.write_text('{}')
            with self.assertRaisesRegex(ValueError, 'manifest changed'):
                verify_receipt(session)
            with self.assertRaisesRegex(ValueError, 'previous VM evidence'):
                prepare(packages, '0.0.1', root/'session', '1'*40)


if __name__ == '__main__':
    unittest.main()
