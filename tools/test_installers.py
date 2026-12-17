from pathlib import Path
import hashlib
import json
import tempfile
import unittest
import xml.etree.ElementTree as ET
import zipfile
from installers import generate_nsis, generate_wix, verify_payload, guid, NS, MIN_WINDOWS_BUILD
from provision_installers import extract_verified_archive


class InstallerTest(unittest.TestCase):
    def fixture(self, directory, version='4.1.1'):
        root = Path(directory) / 'portable package'; root.mkdir()
        for name in ('HMI_Migration_Tool.exe', 'HMI_Migration_Tool.ico', 'LICENSE'):
            (root / name).write_bytes(name.encode())
        (root / 'self-test.json').write_text(json.dumps({'app': 'HMI Migration Tool', 'version': version, 'passed': True}))
        manifest = '\n'.join(f'{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}' for p in sorted(root.iterdir()))
        (root / 'SHA256SUMS.txt').write_text(manifest+'\n')
        return root

    def test_msi_and_setup_use_the_current_version_and_the_same_platform_floor(self):
        with tempfile.TemporaryDirectory() as directory:
            root = self.fixture(directory); files = verify_payload(root, '4.1.1')
            # An aliased root must agree with the canonical verified file list.
            alias = root / '..' / root.name
            self.assertEqual(ET.tostring(generate_wix(alias, '4.1.1', files)),
                             ET.tostring(generate_wix(root.resolve(), '4.1.1', files)))
            tree = generate_wix(root, '4.1.1', files); ns = {'w': NS}
            package = tree.find('w:Package', ns)
            self.assertEqual(package.attrib['Version'], '4.1.1')
            self.assertEqual(package.attrib['Scope'], 'perUser')
            self.assertEqual(package.attrib['UpgradeCode'], guid('upgrade/per-user/x64'))
            self.assertIn(f'HMI_WINDOWS_BUILD >= {MIN_WINDOWS_BUILD}', package.find('w:Launch', ns).attrib['Condition'])
            search = package.find('w:Property[@Id="HMI_WINDOWS_BUILD"]/w:RegistrySearch', ns)
            self.assertEqual(search.attrib['Name'], 'CurrentBuildNumber')
            self.assertEqual(search.attrib['Bitness'], 'always64')
            remembered = package.find('w:Property[@Id="HMI_SAVED_INSTALLFOLDER"]/w:RegistrySearch', ns)
            self.assertEqual(remembered.attrib['Name'], 'InstallFolder')
            self.assertEqual(remembered.attrib['Root'], 'HKCU')
            restore = package.find('w:SetProperty[@Id="INSTALLFOLDER"]', ns)
            self.assertEqual(restore.attrib['Before'], 'CostInitialize')
            self.assertEqual(restore.attrib['Sequence'], 'both')
            self.assertEqual(restore.attrib['Condition'], 'HMI_SAVED_INSTALLFOLDER AND NOT INSTALLFOLDER')
            saved = tree.find('.//w:RegistryValue[@Name="InstallFolder"]', ns)
            self.assertEqual(saved.attrib['Value'], '[INSTALLFOLDER]')
            self.assertEqual(len(tree.findall('.//w:File', ns)), len(files))
            setup = generate_nsis('4.1.1', root/'Setup.exe', root/'App.msi', root)
            self.assertIn('VIProductVersion "4.1.1.0"', setup)
            self.assertIn(f'IntCmp $1 {MIN_WINDOWS_BUILD}', setup)
            self.assertNotIn('@@', setup)
            self.assertGreater(setup.count('\n'), 50)
            self.assertIn('RequestExecutionLevel user', setup)
            # All generated registry writes stay within the current user.
            self.assertTrue(all(e.attrib['Root'] == 'HKCU' for e in tree.findall('.//w:RegistryValue', ns)))
            self.assertFalse(tree.findall('.//w:CustomAction', ns))
            ET.tostring(tree)  # Names/paths are valid XML even in paths with spaces.

    def test_unhashed_or_modified_payload_and_wrong_versions_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = self.fixture(directory)
            with self.assertRaises(ValueError): verify_payload(root, '4.1.2')
            extra = root/'unhashed.dll'; extra.write_bytes(b'extra')
            with self.assertRaises(ValueError): verify_payload(root, '4.1.1')
            extra.unlink(); (root/'HMI_Migration_Tool.exe').write_bytes(b'changed')
            with self.assertRaises(ValueError): verify_payload(root, '4.1.1')

    def test_tool_archive_integrity_and_traversal_are_checked_before_extraction(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory); archive=root/'tool.zip'
            with zipfile.ZipFile(archive,'w') as bundle: bundle.writestr('../outside.txt',b'invalid')
            digest=hashlib.sha256(archive.read_bytes()).hexdigest()
            with self.assertRaises(ValueError): extract_verified_archive(archive,root/'tools',digest)
            self.assertFalse((root/'outside.txt').exists())
            with self.assertRaises(ValueError): extract_verified_archive(archive,root/'tools','0'*64)
