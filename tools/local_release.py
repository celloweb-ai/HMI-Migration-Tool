"""Verify release packages and test their real installer lifecycle in Windows Sandbox.

No application is installed on the host. Build with verify_release_local.ps1;
this driver accepts the exact already-built ZIP/MSI/EXE and retains VM evidence.
"""
from pathlib import Path, PurePosixPath
import argparse
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import time
import tempfile
import uuid
import xml.etree.ElementTree as ET
import zipfile

ROOT = Path(__file__).resolve().parents[1]
TOOLS = ('local_vm_guest.ps1', 'test_installers.ps1')
REQUIRED = ('installed_payload_verified', 'self_test_passed', 'desktop_shortcut_verified',
            'start_menu_shortcut_verified', 'shortcut_repair_verified', 'payload_repair_verified',
            'repair_self_test_passed', 'uninstall_passed', 'shortcuts_removed_on_uninstall',
            'installation_registry_removed', 'passed')


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def read(path):
    return json.loads(Path(path).read_text(encoding='utf-8-sig'))


def save(path, value):
    path = Path(path)
    temporary = path.with_suffix('.partial')
    temporary.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    temporary.replace(path)


def safe_relative(name):
    path = PurePosixPath(name)
    if (not name or path.is_absolute() or '\\' in name or ':' in name
            or re.search(r'[\x00-\x1f<>"|?*]', name)
            or any(part in ('', '.', '..') or part.endswith((' ', '.')) for part in name.split('/'))):
        raise ValueError(f'Unsafe relative path: {name}')
    if any(re.fullmatch(r'(?i)(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])', part.split('.')[0]) for part in path.parts):
        raise ValueError(f'Reserved Windows device path: {name}')
    return path


def check_zip(path, version):
    stem = f'HMI_Migration_Tool_{version}_Windows_x64'
    with zipfile.ZipFile(path) as bundle:
        members = {}
        folded = set()
        total = 0
        for item in bundle.infolist():
            name = safe_relative(item.filename)
            if (name.parts[0] != stem or len(name.parts) < 2 or item.is_dir()
                    or stat.S_ISLNK(item.external_attr >> 16)):
                raise ValueError('Unexpected portable archive member')
            relative = '/'.join(name.parts[1:])
            if relative.casefold() in folded:
                raise ValueError('Duplicate portable archive member')
            folded.add(relative.casefold())
            members[relative] = item
            total += item.file_size
            if total > 1024 ** 3 or len(members) > 10000:
                raise ValueError('Portable archive exceeds extraction limits')
        manifest = bundle.read(members['SHA256SUMS.txt']).decode('utf-8').splitlines()
        expected = {}
        for line in manifest:
            digest, name = line.split('  ', 1)
            safe_relative(name)
            if not re.fullmatch('[a-f0-9]{64}', digest) or name in expected:
                raise ValueError('Invalid portable SHA256 manifest')
            expected[name] = digest
        if set(expected) != set(members) - {'SHA256SUMS.txt'}:
            raise ValueError('Portable inventory is incomplete')
        for name, digest in expected.items():
            with bundle.open(members[name]) as stream:
                if hashlib.file_digest(stream, 'sha256').hexdigest() != digest:
                    raise ValueError(f'Portable payload differs: {name}')
        proof = json.loads(bundle.read(members['self-test.json']))
        if (proof.get('passed') is not True or proof.get('fixture')
                or proof.get('version') != version or proof.get('app') != 'HMI Migration Tool'):
            raise ValueError('Portable acceptance does not match this application/version')
        for name in ('HMI_Migration_Tool.exe', 'HMI_Migration_Tool.ico', 'LICENSE'):
            if name not in members:
                raise ValueError(f'Missing portable asset: {name}')
        return len(members)


def artifacts(directory, version):
    if not re.fullmatch(r'\d+\.\d+\.\d+', version):
        raise ValueError('Use a numeric three-part version')
    stem = f'HMI_Migration_Tool_{version}_Windows_x64'
    rows = []
    for suffix in ('_Portatil.zip', '.msi', '_Setup.exe'):
        path = Path(directory) / (stem + suffix)
        digest = sha(path)
        sidecar = path.with_name(path.name + '.sha256')
        if sidecar.is_file():
            expected, name = sidecar.read_text(encoding='utf-8-sig').strip().split('  ', 1)
            if name != path.name or digest != expected:
                raise ValueError(f'Published package checksum differs: {path.name}')
        rows.append(dict(name=path.name, bytes=path.stat().st_size, sha256=digest))
    return rows, check_zip(Path(directory) / rows[0]['name'], version)


def host_identity():
    if os.name != 'nt':
        raise RuntimeError('The installer VM requires a Windows host')
    import winreg
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r'SOFTWARE\Microsoft\Cryptography',
                        access=winreg.KEY_READ | winreg.KEY_WOW64_64KEY) as key:
        identity = winreg.QueryValueEx(key, 'MachineGuid')[0]
    return hashlib.sha256(identity.encode('utf-8')).hexdigest(), os.environ['COMPUTERNAME']


def sandbox_configuration(input_dir, results_dir):
    root = ET.Element('Configuration')
    for name in ('Networking', 'VGpu', 'AudioInput', 'VideoInput', 'ClipboardRedirection', 'PrinterRedirection'):
        ET.SubElement(root, name).text = 'Disable'
    ET.SubElement(root, 'MemoryInMB').text = '6144'
    folders = ET.SubElement(root, 'MappedFolders')
    for host, guest, readonly in ((input_dir, r'C:\HmiInput', True), (results_dir, r'C:\HmiResults', False)):
        folder = ET.SubElement(folders, 'MappedFolder')
        ET.SubElement(folder, 'HostFolder').text = str(Path(host).resolve())
        ET.SubElement(folder, 'SandboxFolder').text = guest
        ET.SubElement(folder, 'ReadOnly').text = str(readonly).lower()
    command = ET.SubElement(root, 'LogonCommand')
    ET.SubElement(command, 'Command').text = (
        r'powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\HmiInput\local_vm_guest.ps1')
    ET.indent(root)
    return ET.tostring(root, encoding='unicode')


def prepare(directory, version, session, source_commit):
    session = Path(session).resolve()
    if session.exists():
        raise ValueError('Preserve previous VM evidence; choose a new session directory')
    rows, count = artifacts(directory, version)
    identity, computer = host_identity()
    if not re.fullmatch('[a-f0-9]{40}', source_commit):
        raise ValueError('A full binary source commit is required')
    inputs, results = session / 'input', session / 'results'
    inputs.mkdir(parents=True)
    results.mkdir()
    for item in rows:
        shutil.copy2(Path(directory) / item['name'], inputs / item['name'])
        if sha(inputs / item['name']) != item['sha256']:
            raise ValueError('Staged package copy changed')
    scripts = []
    for name in TOOLS:
        shutil.copy2(ROOT / 'tools' / name, inputs / name)
        scripts.append(dict(name=name, sha256=sha(inputs / name)))
    manifest = dict(schema=1, run_id=uuid.uuid4().hex, version=version,
                    source_commit=source_commit, host_id_hash=identity, host_computer_name=computer,
                    artifacts=rows, tools=scripts, payload_files=count)
    save(inputs / 'vm-manifest.json', manifest)
    (session / 'InstallerTests.wsb').write_text(sandbox_configuration(inputs, results), encoding='utf-8')
    save(session / 'host-state.json', dict(state='prepared', run_id=manifest['run_id'],
                                          manifest_sha256=sha(inputs / 'vm-manifest.json')))
    return session


def verify_receipt(session):
    session = Path(session).resolve()
    manifest = read(session / 'input/vm-manifest.json')
    state = read(session / 'host-state.json')
    if state['manifest_sha256'] != sha(session / 'input/vm-manifest.json'):
        raise ValueError('VM input manifest changed')
    for item in manifest['artifacts'] + manifest['tools']:
        if sha(session / 'input' / item['name']) != item['sha256']:
            raise ValueError('VM input changed')
    receipt = read(session / 'results/complete.json')
    if (receipt.get('passed') is not True or receipt.get('schema') != 1
            or receipt.get('run_id') != manifest['run_id'] or receipt.get('version') != manifest['version']
            or receipt.get('host_id_hash') != manifest['host_id_hash']
            or not re.fullmatch('[a-f0-9]{64}', receipt.get('guest_id_hash', ''))
            or receipt['guest_id_hash'] == manifest['host_id_hash']
            or 'Virtual Machine' not in receipt.get('machine', {}).get('model', '')
            or receipt.get('artifacts') != manifest['artifacts'] or receipt.get('tools') != manifest['tools']):
        raise ValueError('VM receipt failed, belongs to another run, or lacks isolation/package proof')
    lifecycle = receipt['lifecycle']
    rows = lifecycle.get('routes', [])
    if (lifecycle.get('passed') is not True or lifecycle.get('version') != manifest['version']
            or lifecycle.get('payload_files') != manifest['payload_files'] or len(rows) != 2
            or {row.get('route') for row in rows} != {'msi', 'setup'}
            or any(row.get(field) is not True for row in rows for field in REQUIRED)):
        raise ValueError('Installation/repair/uninstallation was not completed for both routes')
    for field, ending in (('msi_sha256', '.msi'), ('setup_sha256', '_Setup.exe')):
        if lifecycle.get(field) != next(a['sha256'] for a in manifest['artifacts'] if a['name'].endswith(ending)):
            raise ValueError('Lifecycle tested a different installer')
    files = {}
    results = session / 'results'
    for item in receipt.get('files', []):
        path = results / str(safe_relative(item['name']))
        if not path.resolve().is_relative_to(results) or item['name'] in files:
            raise ValueError('Invalid VM evidence inventory')
        if path.stat().st_size != item['bytes'] or sha(path) != item['sha256']:
            raise ValueError('VM evidence changed')
        files[item['name']] = item
    actual = {p.relative_to(results).as_posix() for p in results.rglob('*') if p.is_file()
              and p.name not in ('heartbeat.json', 'complete.json')}
    if set(files) != actual:
        raise ValueError('VM evidence inventory is incomplete')
    for route in ('msi', 'setup'):
        for phase in ('install', 'repair', 'uninstall'):
            if f'evidence/{route}-{phase}.log' not in files:
                raise ValueError('Missing genuine MSI lifecycle log')
        for phase in ('installed', 'repaired'):
            name = f'evidence/{route}-{phase}-self-test/self-test.json'
            if name not in files:
                raise ValueError('Missing installed application self-test')
            proof = read(results / name)
            if (proof.get('passed') is not True or proof.get('fixture')
                    or proof.get('app') != 'HMI Migration Tool' or proof.get('version') != manifest['version']):
                raise ValueError('Installed application self-test did not pass')
            portable = next(a for a in manifest['artifacts'] if a['name'].endswith('_Portatil.zip'))
            stem = f"HMI_Migration_Tool_{manifest['version']}_Windows_x64"
            with zipfile.ZipFile(session / 'input' / portable['name']) as bundle:
                expected = json.loads(bundle.read(stem + '/self-test.json'))
            if (not expected.get('checks') or proof.get('checks') != expected['checks']):
                raise ValueError('Installed self-test omitted acceptance checks')
    return dict(passed=True, version=manifest['version'], source_commit=manifest['source_commit'],
                run_id=manifest['run_id'], origin='local Windows Sandbox; no GitHub Actions',
                artifacts=manifest['artifacts'], payload_files=manifest['payload_files'],
                lifecycle=rows, receipt_sha256=sha(results / 'complete.json'), evidence_files=len(files))


def run_vm(session, timeout=1800):
    session = Path(session).resolve()
    state = read(session / 'host-state.json')
    if state['state'] != 'prepared':
        raise ValueError('This VM session was already launched; collect it or prepare a fresh run')
    manifest = read(session / 'input/vm-manifest.json')
    if state['manifest_sha256'] != sha(session / 'input/vm-manifest.json'):
        raise ValueError('Manifest changed before VM launch')
    for item in manifest['artifacts'] + manifest['tools']:
        if sha(session / 'input' / item['name']) != item['sha256']:
            raise ValueError('VM input changed before launch')
    executable = Path(os.environ.get('WINDIR', r'C:\Windows')) / 'System32/WindowsSandbox.exe'
    if not executable.is_file():
        raise RuntimeError('Enable Windows Sandbox and complete any required host restart first')
    print(f'VM session: {session}', flush=True)
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = 0
    with (session / 'sandbox-launch.log').open('wb') as log:
        process = subprocess.Popen([str(executable), str(session / 'InstallerTests.wsb')],
                                   stdout=log, stderr=subprocess.STDOUT, startupinfo=startup)
        state.update(state='running', launcher_pid=process.pid)
        save(session / 'host-state.json', state)
        started, last_phase = time.monotonic(), None
        while not (session / 'results/complete.json').is_file():
            heartbeat = session / 'results/heartbeat.json'
            if heartbeat.is_file():
                try:
                    phase = read(heartbeat)['phase']
                    if phase != last_phase:
                        print('VM: ' + phase, flush=True)
                        last_phase = phase
                except (OSError, ValueError, KeyError):
                    pass  # Guest may be replacing its progress file, never its final receipt.
            if process.poll() not in (None, 0):
                state.update(state='failed', exit_code=process.returncode)
                save(session / 'host-state.json', state)
                raise RuntimeError(f'Windows Sandbox failed to start ({process.returncode})')
            if time.monotonic() - started > timeout:
                if process.poll() is None:
                    process.terminate()  # Only the launcher created by this run.
                state['state'] = 'timeout'
                save(session / 'host-state.json', state)
                raise TimeoutError('No complete VM receipt; inspect this session before retrying')
            time.sleep(2)
    try:
        proof = verify_receipt(session)
    except (OSError, ValueError, KeyError):
        state['state'] = 'failed'
        save(session / 'host-state.json', state)
        raise
    state['state'] = 'passed'
    save(session / 'host-state.json', state)
    save(session / 'VM-Verification.json', proof)
    return proof


def publish_evidence(session, destination, repository=None):
    """Append a nonce-named attestation; never rebuild or replace a released binary."""
    session, destination = Path(session).resolve(), Path(destination).resolve()
    proof = verify_receipt(session)
    existing, _ = artifacts(destination, proof['version'])
    if existing != proof['artifacts']:
        raise ValueError('Destination contains different release binaries')
    prefix = f"HMI_Migration_Tool_{proof['version']}_Windows_x64_VM-{proof['run_id'][:8]}"
    with tempfile.TemporaryDirectory(prefix='attestation-', dir=session) as temporary:
        staged = Path(temporary)
        save(staged / (prefix + '_Verification.json'), proof)
        lifecycle = next((session/'results').glob('*_InstallationTests.json'))
        shutil.copy2(lifecycle, staged / (prefix + '_InstallationTests.json'))
        with zipfile.ZipFile(staged / (prefix + '_Evidence.zip'), 'w', zipfile.ZIP_DEFLATED) as bundle:
            receipt = read(session/'results/complete.json')
            for name in sorted([row['name'] for row in receipt['files']] + ['complete.json']):
                bundle.write(session/'results'/name, name)
        files = sorted(staged.iterdir())
        (staged / (prefix + '_SHA256SUMS.txt')).write_text(''.join(
            sha(path) + '  ' + path.name + '\n' for path in files), encoding='ascii')
        published = []
        for source in sorted(staged.iterdir()):
            target = destination/source.name
            if target.exists():
                if sha(target) != sha(source):
                    raise ValueError('Preserve an existing different attestation')
            else:
                with target.open('xb') as stream, source.open('rb') as incoming:
                    shutil.copyfileobj(incoming, stream)
            if sha(target) != sha(source):
                raise ValueError('Published attestation copy differs')
            published.append(dict(name=target.name, bytes=target.stat().st_size, sha256=sha(target)))
    result = dict(passed=True, version=proof['version'], run_id=proof['run_id'],
                  destination=str(destination), files=published, binaries_unchanged=True)
    if repository:
        if not re.fullmatch(r'[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+', repository):
            raise ValueError('Invalid GitHub repository')
        gh = shutil.which('gh')
        if not gh:
            raise RuntimeError('GitHub CLI is required to upload attestation assets')
        endpoint = f"repos/{repository}/releases/tags/v{proof['version']}"
        def release():
            return json.loads(subprocess.check_output([gh, 'api', endpoint], text=True, encoding='utf-8'))
        before = release()
        if before.get('draft') or before.get('immutable'):
            raise ValueError('The existing release must be published and allow supplementary assets')
        assets = {a['name']:a for a in before['assets']}
        for item in proof['artifacts']:
            asset = assets[item['name']]
            if asset['size'] != item['bytes'] or asset.get('digest') != 'sha256:'+item['sha256']:
                raise ValueError('GitHub contains different release binaries')
        for item in published:
            old = assets.get(item['name'])
            if old:
                if old.get('digest') != 'sha256:'+item['sha256']:
                    raise ValueError('Preserve an existing GitHub attestation')
            else:
                subprocess.run([gh, 'release', 'upload', f"v{proof['version']}",
                                str(destination/item['name']), '--repo', repository], check=True)
        after = {a['name']:a for a in release()['assets']}
        for item in published + proof['artifacts']:
            if after[item['name']]['size'] != item['bytes'] or after[item['name']].get('digest') != 'sha256:'+item['sha256']:
                raise ValueError('GitHub readback does not match this attestation')
        result['github_url'] = before['html_url']
    save(session/'publication.json', result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)
    test = sub.add_parser('test-installers')
    test.add_argument('--packages', required=True, type=Path)
    test.add_argument('--version', required=True)
    test.add_argument('--source-commit', required=True)
    test.add_argument('--session', required=True, type=Path)
    test.add_argument('--prepare-only', action='store_true')
    for command in ('run', 'collect'):
        child = sub.add_parser(command)
        child.add_argument('--session', required=True, type=Path)
    publish = sub.add_parser('publish-evidence')
    publish.add_argument('--session', required=True, type=Path)
    publish.add_argument('--destination', required=True, type=Path)
    publish.add_argument('--github-repo')
    args = parser.parse_args()
    if args.command == 'test-installers':
        session = prepare(args.packages, args.version, args.session, args.source_commit)
        if args.prepare_only:
            print(f'Prepared, not tested: {session}')
            return
        proof = run_vm(session)
    elif args.command == 'run':
        proof = run_vm(args.session)
    elif args.command == 'collect':
        proof = verify_receipt(args.session)
        save(args.session / 'VM-Verification.json', proof)
    else:
        proof = publish_evidence(args.session, args.destination, args.github_repo)
    print(json.dumps(proof, ensure_ascii=False, indent=2), flush=True)


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, KeyError, RuntimeError) as exc:
        print(str(exc), file=sys.stderr)
        raise SystemExit(1)
