"""Provision pinned installer compilers inside .dev; no system-wide installation."""
from pathlib import Path, PurePosixPath
import hashlib
import os
import subprocess
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
TOOLS = ROOT / '.dev/installer-tools'
NSIS_VERSION = '3.13'
NSIS_URL = 'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip'
NSIS_SHA256 = 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8'
WIX_VERSION = '4.0.6'


def extract_verified_archive(archive, destination, digest):
    if hashlib.sha256(archive.read_bytes()).hexdigest() != digest:
        raise ValueError('Installer tool archive SHA-256 mismatch')
    destination = destination.resolve()
    with zipfile.ZipFile(archive) as bundle:
        for entry in bundle.infolist():
            parts = PurePosixPath(entry.filename).parts
            target = destination.joinpath(*parts).resolve()
            if '\\' in entry.filename or not target.is_relative_to(destination):
                raise ValueError('Installer tool archive path escaped its directory')
        bundle.extractall(destination)


def main():
    TOOLS.mkdir(parents=True, exist_ok=True)
    if not TOOLS.resolve().is_relative_to(ROOT):
        raise ValueError('Installer tools escaped the repository')
    nsis = TOOLS / f'nsis/nsis-{NSIS_VERSION}/makensis.exe'
    if not nsis.is_file():
        archive = TOOLS / f'nsis-{NSIS_VERSION}.zip'
        request = urllib.request.Request(NSIS_URL, headers={'User-Agent': 'HMI-Migration-Tool-build'})
        with urllib.request.urlopen(request, timeout=60) as response, archive.open('wb') as output:
            while block := response.read(131072):
                output.write(block)
        extract_verified_archive(archive, TOOLS / 'nsis', NSIS_SHA256)
    wix = TOOLS / 'wix/wix.exe'
    if not wix.is_file():
        subprocess.run(['dotnet', 'tool', 'install', 'wix', '--version', WIX_VERSION,
                        '--tool-path', str(wix.parent)], check=True, timeout=300,
                       env={**os.environ, 'DOTNET_ROLL_FORWARD': 'Major',
                            'DOTNET_CLI_HOME': str(TOOLS / 'dotnet-home')})
    if not wix.is_file() or not nsis.is_file():
        raise RuntimeError('Installer compilers were not provisioned')
    print(f'WiX {WIX_VERSION}: {wix}\nNSIS {NSIS_VERSION}: {nsis}')


if __name__ == '__main__':
    main()
