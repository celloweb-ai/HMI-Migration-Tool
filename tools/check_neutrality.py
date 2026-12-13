"""Fail CI when project-specific identifiers occur in tracked sources or a portable package.

Policy identifiers are represented as fingerprints, so the policy does not itself
publish the identifiers it prohibits. Binary scanning examines printable metadata;
visual fixtures are generated from the neutral, tracked drawing sources.
"""
from pathlib import Path
import argparse,hashlib,re,subprocess

POLICY = set(['0f9c6877b9e900ca618d7c2bf5a4218bd6a7e9fe40496bfea19e0f38245fff0c', '17a1a4904c21879533962cbe61defc3b3f12345c392370a93a4f5b434485fc6f', '312b90b2c3dab798cb6146e6e681c42d3cc371d576e05b431c9cdd91b86d215d', '47fc94080d2666129fc13e04f872ef56c15e5f2956c8f35fdf7538e087688f2e', '4d133a053056afbae0fddc4ae1e7c8372580ca4d422f37730438a78b0f658a34', '527ada4af7df122634c6f416bea51b838096b85b96b4e55690fdfd47f2a928da', '66ab49c3bfc68de3f542da80a6173070d68eaac50b9d0517c939b60966f2650b', '6919ef3b7ee715652c1b08c8586bba352a649dd0466124e40dc785e028060e2e', '7354a0024740d89096dc6137ff3bb47df328ab8ea22f20e88c059d387e58aeae', '991bc95611e8318c8d0773e9ca11805bbf43e768b5a540ba1ed3b70979e28ef4', 'aba4479681439afddecbb3616a67551e9982aeaf5d29fa0c3b1956ed2d0c8b93', 'c5cbed480aa2f1a4b3549f65459ca3b3405d440e6ea99e835a49cc3ca027c948', 'd37710b59ebb63df34318debabdc546337e329f381eef683b39ea0ee8ed08290', 'e224e66fb84c63ed3295f06f9e1075e2b3967d54de1b2de2010cfdb54a03a891'])
EXACT_CASE_POLICY = set(['6298475a1f3b5a7070b60179919d51215b18fdb0306e2012ed0edd3c6e992bb3'])
TEXT_EXTENSIONS = {'.rs','.py','.md','.json','.pivision','.toml','.lock','.txt','.yml','.yaml','.csv','.cmd','.ps1','.gitignore','.gitattributes','.svg'}

def blocked_text(text):
    words = re.findall(r'[A-Za-z0-9]+', text)
    for width in range(1,5):
        for offset in range(len(words)-width+1):
            phrase=' '.join(words[offset:offset+width])
            if hashlib.sha256(phrase.lower().encode()).hexdigest() in POLICY:
                return True
            if hashlib.sha256(phrase.encode()).hexdigest() in EXACT_CASE_POLICY:
                return True
    return False

def check_file(path):
    data=path.read_bytes()
    if path.suffix.lower() in TEXT_EXTENSIONS or path.name in {'LICENSE','.gitignore','.gitattributes'}:
        try:
            text=data.decode('utf-8-sig')
        except UnicodeDecodeError:
            text=data.decode('latin-1')
        return blocked_text(text)
    for raw in re.findall(rb'[\x09\x0a\x0d\x20-\x7e]{8,}',data):
        if blocked_text(raw.decode('ascii')):
            return True
    for raw in re.findall(rb'(?:[\x20-\x7e]\x00){8,}',data):
        if blocked_text(raw.decode('utf-16-le')):
            return True
    return False

def check(paths,root):
    failed=[]
    for path in paths:
        if not path.is_file():
            continue
        relative=path.relative_to(root)
        if blocked_text(relative.as_posix()) or check_file(path):
            failed.append(relative.as_posix())
    return failed

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    options=parser.add_mutually_exclusive_group(required=True)
    options.add_argument('--repo',action='store_true')
    options.add_argument('--package-dir',type=Path)
    args=parser.parse_args()
    if args.repo:
        root=Path(__file__).resolve().parents[1]
        names=subprocess.check_output(['git','ls-files','--cached','--others','--exclude-standard','-z'],cwd=root).decode().split('\0')
        paths=[root/name for name in set(names) if name]
    else:
        root=args.package_dir.resolve()
        paths=list(root.rglob('*'))
    failed=check(paths,root)
    if failed:
        for name in failed:
            print(f'Neutrality check failed: {name}')
        raise SystemExit(1)
    print('Neutrality check passed')

if __name__=='__main__':
    main()
