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
    def test_desktop_shortcut_is_installed_by_default_for_both_routes_and_owned_by_msi(self):
        with tempfile.TemporaryDirectory() as directory:
            root = self.fixture(directory)
            tree = generate_wix(root, '4.1.1', verify_payload(root, '4.1.1'))
            ns = {'w': NS}
            self.assertIsNotNone(tree.find('.//w:StandardDirectory[@Id="DesktopFolder"]', ns))
            component = next(c for c in tree.findall('.//w:Component', ns)
                             if any(f.attrib['Name'] == 'HMI_Migration_Tool.exe' for f in c.findall('w:File', ns)))
            link = component.find('w:Shortcut[@Id="AppDesktopShortcut"]', ns)
            self.assertIsNotNone(link)
            self.assertEqual(link.attrib['Name'], 'HMI Migration Tool')
            self.assertEqual(link.attrib['Directory'], 'DesktopFolder')
            self.assertEqual(link.attrib['WorkingDirectory'], 'INSTALLFOLDER')
            self.assertEqual(link.attrib['Icon'], 'AppIcon')
            exe = next(f for f in tree.findall('.//w:File', ns) if f.attrib['Name'] == 'HMI_Migration_Tool.exe')
            self.assertEqual(link.attrib['Target'], '[#' + exe.attrib['Id'] + ']')
            key = component.find('w:RegistryValue', ns)
            self.assertEqual(key.attrib['Root'], 'HKCU')
            self.assertEqual(key.attrib['KeyPath'], 'yes')
            self.assertFalse(tree.findall('.//w:StandardDirectory[@Id="DesktopFolder"]//w:RemoveFolder', ns))
            self.assertFalse(component.findall('w:Condition', ns))
            feature = tree.find('.//w:Feature[@Id="Main"]', ns)
            self.assertIsNotNone(feature.find(f'w:ComponentRef[@Id="{component.attrib["Id"]}"]', ns))
            setup = generate_nsis('4.1.1', root/'Setup.exe', root/'App.msi', root)
            self.assertIn('msiexec.exe', setup)
            self.assertNotIn('CreateShortCut', setup, 'Both routes must use the MSI-owned link')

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
            self.assertIn('File "/oname=App.msi"', setup)
            self.assertIn('$PLUGINSDIR\\App.msi', setup)
            self.assertNotIn('$PLUGINSDIR\\HMI_Migration_Tool.msi', setup,
                             'The registered MSI source name must match the supplied repair package')
            # All generated registry writes stay within the current user.
            self.assertTrue(all(e.attrib['Root'] == 'HKCU' for e in tree.findall('.//w:RegistryValue', ns)))
            self.assertFalse(tree.findall('.//w:CustomAction', ns))
            ET.tostring(tree)  # Names/paths are valid XML even in paths with spaces.

    def test_setup_trims_trailing_separators_and_preserves_drive_roots_before_msiexec(self):
        root = Path('portable package')
        setup = generate_nsis('4.1.1', root/'Setup.exe', root/'App with spaces.msi', root)
        # Match the actual runtime checks; INSTDIR is chosen after the script is generated.
        expected = r"""  StrCpy $1 "$INSTDIR"
trim_install_folder:
  StrCpy $2 $1 1 -1
  StrCmp $2 '\' 0 install_folder_ready
  StrCpy $2 $1 1 -2
  StrCmp $2 ':' install_drive_root
  StrCpy $1 $1 -1
  Goto trim_install_folder
install_drive_root:
  StrCpy $1 "$1."
install_folder_ready:
  ClearErrors
  ExecWait """
        self.assertIn(expected, setup)
        command, = (line for line in setup.splitlines() if 'ExecWait ' in line)
        self.assertIn(r'/i "$PLUGINSDIR\App with spaces.msi" /qn /norestart INSTALLFOLDER="$1" /L*v "', command)
        self.assertNotIn('INSTALLFOLDER="$INSTDIR"', setup)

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
