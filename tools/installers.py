"""Reproducible per-user MSI and Setup builds from a verified portable package.

Uses WiX 4.0.6 and NSIS 3.13; provision with tools/provision_installers.py.
No application install or system policy changes occur during this build.
"""
from pathlib import Path
import argparse, hashlib, json, os, re, shutil, subprocess, tempfile, tomllib, uuid
import xml.etree.ElementTree as ET

ROOT=Path(__file__).resolve().parents[1]
NAME='HMI Migration Tool'
MIN_WINDOWS_BUILD=10240
NS='http://wixtoolset.org/schemas/v4/wxs'
ET.register_namespace('',NS)

def sha(path):
    with Path(path).open('rb') as stream: return hashlib.file_digest(stream,'sha256').hexdigest()

def node(parent,tag,**attrs): return ET.SubElement(parent,f'{{{NS}}}{tag}',attrs)
def ident(prefix,value): return prefix+hashlib.sha256(value.encode()).hexdigest()[:24]
def guid(value): return str(uuid.uuid5(uuid.NAMESPACE_URL,'https://github.com/celloweb-ai/HMI-Migration-Tool/'+value)).upper()

def verify_payload(payload,version):
    payload=Path(payload).resolve()
    files=sorted(p for p in payload.rglob('*') if p.is_file())
    manifest={}
    for line in (payload/'SHA256SUMS.txt').read_text(encoding='utf-8').splitlines():
        digest,relative=line.split('  ',1)
        if relative in manifest or not re.fullmatch('[a-f0-9]{64}',digest): raise ValueError('Invalid package manifest')
        path=(payload/relative).resolve()
        if not path.is_relative_to(payload) or path==payload: raise ValueError('Package path escaped its root')
        if not path.is_file() or sha(path)!=digest: raise ValueError(f'Package integrity mismatch: {relative}')
        manifest[relative]=digest
    actual={p.relative_to(payload).as_posix() for p in files if p.name!='SHA256SUMS.txt'}
    if actual!=set(manifest): raise ValueError('Package manifest must cover every payload file')
    if any(not p.resolve().is_relative_to(payload) for p in files): raise ValueError('Payload link escaped its root')
    proof=json.loads((payload/'self-test.json').read_text(encoding='utf-8'))
    if proof.get('passed') is not True or proof.get('version')!=version or proof.get('app')!=NAME: raise ValueError('Portable acceptance does not match this version')
    for name in ('HMI_Migration_Tool.exe','HMI_Migration_Tool.ico','LICENSE'):
        if not (payload/name).is_file(): raise ValueError(f'Missing installer asset: {name}')
    return files

def generate_wix(payload,version,files):
    # Windows temporary directories may use a short (8.3) alias, while the
    # verified file list is canonical. Compare only canonical paths.
    payload = Path(payload).resolve()
    files = [Path(path).resolve() for path in files]
    root = ET.Element(f'{{{NS}}}Wix')
    package = node(root, 'Package', Name=NAME, Manufacturer='celloweb-ai', Version=version,
                   Language='1046', Scope='perUser', InstallerVersion='500',
                   ProductCode=guid('product/per-user/x64/' + version),
                   UpgradeCode=guid('upgrade/per-user/x64'))
    node(package, 'SummaryInformation', Description=NAME + ' ' + version,
         Manufacturer='celloweb-ai')
    node(package, 'MajorUpgrade', Schedule='afterInstallInitialize',
         DowngradeErrorMessage='Uma versao mais recente do HMI Migration Tool ja esta instalada.')
    node(package, 'MediaTemplate', EmbedCab='yes', CompressionLevel='high')
    requirement=node(package,'Property',Id='HMI_WINDOWS_BUILD',Secure='yes')
    node(requirement,'RegistrySearch',Id='ReadWindowsBuild',Root='HKLM',Key=r'SOFTWARE\Microsoft\Windows NT\CurrentVersion',Name='CurrentBuildNumber',Type='raw',Bitness='always64')
    node(package,'Launch',Condition=f'Installed OR (VersionNT64 AND NOT ALLUSERS AND HMI_WINDOWS_BUILD >= {MIN_WINDOWS_BUILD})',Message='Este aplicativo requer Windows 10/11 x64 e instalacao para o usuario atual.')
    node(package, 'Icon', Id='AppIcon', SourceFile=str(payload / 'HMI_Migration_Tool.ico'))
    node(package, 'Property', Id='ARPPRODUCTICON', Value='AppIcon')
    node(package, 'Property', Id='ARPNOMODIFY', Value='1')
    node(package, 'Property', Id='ARPURLINFOABOUT', Value='https://github.com/celloweb-ai/HMI-Migration-Tool')
    remembered = node(package, 'Property', Id='HMI_SAVED_INSTALLFOLDER', Secure='yes')
    node(remembered, 'RegistrySearch', Id='ReadInstalledFolder', Root='HKCU',
         Key=r'Software\celloweb-ai\HMI Migration Tool', Name='InstallFolder',
         Type='raw', Bitness='always64')
    node(package, 'SetProperty', Id='INSTALLFOLDER', Value='[HMI_SAVED_INSTALLFOLDER]',
         Before='CostInitialize', Sequence='both',
         Condition='HMI_SAVED_INSTALLFOLDER AND NOT INSTALLFOLDER')
    local = node(package, 'StandardDirectory', Id='LocalAppDataFolder')
    programs = node(local, 'Directory', Id='UserPrograms', Name='Programs')
    installation = node(programs, 'Directory', Id='INSTALLFOLDER', Name=NAME)
    directories = {'': installation}
    for path in files:
        relative = path.relative_to(payload)
        current = installation
        partial = Path()
        for part in relative.parts[:-1]:
            partial /= part
            key = partial.as_posix()
            if key not in directories:
                directories[key] = node(current, 'Directory', Id=ident('d', key), Name=part)
            current = directories[key]
    components = []
    file_ids = {}
    file_components = {}
    for path in files:
        relative = path.relative_to(payload)
        key = relative.as_posix()
        parent = directories.get(relative.parent.as_posix(), installation)
        cid, fid = ident('c', key), ident('f', key)
        components.append(cid)
        file_ids[key] = fid
        component = node(parent, 'Component', Id=cid, Guid=guid('component/' + key), Bitness='always64')
        file_components[key] = component
        file_node = node(component, 'File', Id=fid, Source=str(path), Name=path.name)
        if path.suffix.lower() == '.ttf':
            file_node.set('DefaultLanguage', '0')
        node(component, 'RegistryValue', Root='HKCU', Key=r'Software\celloweb-ai\HMI Migration Tool\Components',
             Name=cid, Value=version, Type='string', KeyPath='yes')
    for key, directory in directories.items():
        cid = ident('folder', key)
        components.append(cid)
        component = node(directory, 'Component', Id=cid, Guid=guid('folder/' + key), Bitness='always64')
        node(component, 'RemoveFolder', Id=ident('remove', key), On='uninstall')
        node(component, 'RegistryValue', Root='HKCU', Key=r'Software\celloweb-ai\HMI Migration Tool\Folders',
             Name=cid, Value=version, Type='string', KeyPath='yes')
    programs_cleanup = node(programs, 'Component', Id='UserProgramsCleanup',
                            Guid=guid('folder/user-programs'), Bitness='always64')
    node(programs_cleanup, 'RemoveFolder', Id='RemoveUserProgramsIfEmpty', On='uninstall')
    node(programs_cleanup, 'RegistryValue', Root='HKCU',
         Key=r'Software\celloweb-ai\HMI Migration Tool\Folders',
         Name='ProgramsParent', Value=version, Type='string', KeyPath='yes')
    components.append('UserProgramsCleanup')
    menu = node(package, 'StandardDirectory', Id='ProgramMenuFolder')
    app_menu = node(menu, 'Directory', Id='AppMenu', Name=NAME)
    shortcut = node(app_menu, 'Component', Id='StartMenuShortcut', Guid=guid('start-menu'), Bitness='always64')
    node(file_components['HMI_Migration_Tool.exe'], 'Shortcut', Directory='AppMenu',
         Id='AppShortcut', Name=NAME, Target='[#' + file_ids['HMI_Migration_Tool.exe'] + ']',
         WorkingDirectory='INSTALLFOLDER', Icon='AppIcon')
    node(shortcut, 'RemoveFolder', Id='RemoveAppMenu', On='uninstall')
    node(shortcut, 'RegistryValue', Root='HKCU', Key=r'Software\celloweb-ai\HMI Migration Tool',
         Name='InstalledVersion', Value=version, Type='string', KeyPath='yes')
    node(shortcut, 'RegistryValue', Root='HKCU', Key=r'Software\celloweb-ai\HMI Migration Tool',
         Name='InstallFolder', Value='[INSTALLFOLDER]', Type='string')
    components.append('StartMenuShortcut')
    node(package, 'StandardDirectory', Id='DesktopFolder')
    # Own both shortcuts with their target executable's component (ICE69).
    node(file_components['HMI_Migration_Tool.exe'], 'Shortcut', Id='AppDesktopShortcut', Directory='DesktopFolder',
         Name=NAME, Target='[#' + file_ids['HMI_Migration_Tool.exe'] + ']',
         WorkingDirectory='INSTALLFOLDER', Icon='AppIcon')
    # The link is owned by this component. Never remove the user's Desktop folder.
    feature = node(package, 'Feature', Id='Main', Title=NAME, Level='1')
    for component in components:
        node(feature, 'ComponentRef', Id=component)
    ET.indent(root)
    return root

NSIS_TEMPLATE = r'''Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
Name "HMI Migration Tool @@VERSION@@"
OutFile "@@EXE@@"
RequestExecutionLevel user
SetCompressor /SOLID lzma
CRCCheck force
InstallDir "$LOCALAPPDATA\Programs\HMI Migration Tool"
VIProductVersion "@@VERSION@@.0"
VIAddVersionKey /LANG=1046 "ProductName" "HMI Migration Tool"
VIAddVersionKey /LANG=1046 "ProductVersion" "@@VERSION@@"
VIAddVersionKey /LANG=1046 "FileVersion" "@@VERSION@@.0"
VIAddVersionKey /LANG=1046 "FileDescription" "Instalador do HMI Migration Tool"
VIAddVersionKey /LANG=1046 "LegalCopyright" "celloweb-ai"
!define MUI_ICON "@@ICON@@"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_NOREBOOTSUPPORT
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "@@LICENSE@@"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "PortugueseBR"
Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Este instalador requer Windows x64."
    SetErrorLevel 1633
    Abort
  ${EndIf}
  SetRegView 64
  ClearErrors
  ReadRegStr $1 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion" "CurrentBuildNumber"
  IfErrors windows_too_old
  IntCmp $1 @@MIN_BUILD@@ windows_supported windows_too_old windows_supported
windows_too_old:
  IfSilent +2
  MessageBox MB_OK|MB_ICONSTOP "Este aplicativo requer Windows 10 ou 11."
  SetErrorLevel 1633
  Abort
windows_supported:
FunctionEnd
Section "Instalar"
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "/oname=@@MSI_NAME@@" "@@MSI@@"
  DetailPrint "Instalando HMI Migration Tool para o usuario atual..."
  ; A trailing backslash can escape the closing quote in the MSI command line.
  ; Keep the wizard's directory intact. A drive root must stay absolute (C:\. not C:).
  StrCpy $1 "$INSTDIR"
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
  ExecWait '"$SYSDIR\msiexec.exe" /i "$PLUGINSDIR\@@MSI_NAME@@" /qn /norestart INSTALLFOLDER="$1" /L*v "$TEMP\HMI_Migration_Tool_@@VERSION@@_install.log"' $0
  IfErrors launch_failed
  StrCmp $0 0 success
  StrCmp $0 3010 reboot_needed
  SetErrorLevel $0
  IfSilent +2
  MessageBox MB_OK|MB_ICONSTOP "A instalacao terminou com codigo $0. Consulte o log em $TEMP\HMI_Migration_Tool_@@VERSION@@_install.log."
  Abort
launch_failed:
  SetErrorLevel 1603
  IfSilent +2
  MessageBox MB_OK|MB_ICONSTOP "Nao foi possivel iniciar o Windows Installer."
  Abort
reboot_needed:
  SetErrorLevel 3010
  IfSilent +2
  MessageBox MB_OK|MB_ICONINFORMATION "Instalacao concluida. Reinicie o Windows quando for conveniente."
  Goto done
success:
  SetErrorLevel 0
done:
SectionEnd
'''

def nsis_escape(value):
    return str(value).replace('$', '$$').replace('"', r'$\"')

def generate_nsis(version,exe,msi,payload):
    text=NSIS_TEMPLATE
    values={'VERSION':version,'MIN_BUILD':MIN_WINDOWS_BUILD,'EXE':exe,'MSI':msi,'MSI_NAME':Path(msi).name,'ICON':payload/'HMI_Migration_Tool.ico','LICENSE':payload/'LICENSE'}
    for key,value in values.items(): text=text.replace('@@'+key+'@@',nsis_escape(value))
    return text

def run(command,log,env):
    with Path(log).open('w',encoding='utf-8') as output:
        result=subprocess.run([str(x) for x in command],stdout=output,stderr=subprocess.STDOUT,env=env,timeout=600,creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
    if result.returncode: raise RuntimeError(f'{Path(log).name}: process exited {result.returncode}; inspect {log}')

def executable(value):
    path=Path(shutil.which(str(value)) or value)
    if not path.is_file(): raise FileNotFoundError(f'Installer tool absent: {value}; run python tools/provision_installers.py')
    return path.resolve()

def build(payload,version,destination,wix,nsis,seven_zip):
    if not re.fullmatch(r'\d+\.\d+\.\d+',version): raise ValueError('MSI requires a numeric three-part version')
    payload=Path(payload).resolve();destination=Path(destination).resolve();destination.mkdir(parents=True,exist_ok=True)
    files=verify_payload(payload,version)
    work_parent=ROOT/'.dev/installer-build';work_parent.mkdir(parents=True,exist_ok=True)
    if not work_parent.resolve().is_relative_to(ROOT): raise ValueError('Installer workspace escaped the repository')
    work=Path(tempfile.mkdtemp(prefix='build-',dir=work_parent))
    env={**os.environ,'DOTNET_ROLL_FORWARD':'Major','DOTNET_CLI_HOME':str(ROOT/'.dev/dotnet-home')}
    stem=f'HMI_Migration_Tool_{version}_Windows_x64'
    msi=work/(stem+'.msi');exe=work/(stem+'_Setup.exe')
    tree=generate_wix(payload,version,files);source=work/'Package.wxs';ET.ElementTree(tree).write(source,encoding='utf-8',xml_declaration=True)
    run([wix,'build',source,'-arch','x64','-out',msi,'-intermediatefolder',work/'obj'],work/'wix-build.log',env)
    run([wix,'msi','validate',msi],work/'msi-validation.log',env)
    run([wix,'msi','decompile',msi,'-o',work/'decompiled.wxs','-x',work/'msi-extracted'],work/'msi-extract.log',env)
    for path in files:
        relative=path.relative_to(payload).as_posix();extracted=work/'msi-extracted/File'/ident('f',relative)
        if not extracted.is_file() or sha(extracted)!=sha(path): raise RuntimeError(f'MSI payload differs: {relative}')
    script=work/'Setup.nsi';script.write_text(generate_nsis(version,exe,msi,payload),encoding='utf-8-sig')
    run([nsis,'/WX','/V3',script],work/'nsis-build.log',env)
    run([seven_zip,'x',exe,'-o'+str(work/'exe-extracted'),'-y'],work/'exe-extract.log',env)
    embedded=list((work/'exe-extracted').rglob(msi.name))
    if len(embedded)!=1 or sha(embedded[0])!=sha(msi): raise RuntimeError('Setup embedded MSI differs')
    published=[]
    for file in (msi,exe):
        target=destination/file.name
        file.replace(target)
        target.with_suffix(target.suffix+'.sha256').write_text(f'{sha(target)}  {target.name}\n',encoding='ascii')
        published.append(target)
    report={'version':version,'app':NAME,'payload_files':len(files),'scope':'per-user','minimum_windows_build':MIN_WINDOWS_BUILD,'source_package':str(payload),'work':str(work),'msi_payload_verified':True,'setup_payload_verified':True,'installers':[{'path':str(p),'sha256':sha(p),'bytes':p.stat().st_size} for p in published]}
    (destination/(stem+'_Installers.json')).write_text(json.dumps(report,indent=2)+'\n',encoding='utf-8')
    return report

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--package-dir',type=Path);parser.add_argument('--output',type=Path,default=ROOT/'release')
    parser.add_argument('--wix',default=os.environ.get('WIX_EXE',str(ROOT/'.dev/installer-tools/wix/wix.exe')))
    parser.add_argument('--nsis',default=os.environ.get('NSIS_EXE',str(ROOT/'.dev/installer-tools/nsis/nsis-3.13/makensis.exe')))
    parser.add_argument('--seven-zip',default='7z');args=parser.parse_args()
    version=tomllib.loads((ROOT/'Cargo.toml').read_text(encoding='utf-8'))['package']['version']
    payload=args.package_dir or ROOT/'release'/f'HMI_Migration_Tool_{version}_Windows_x64'
    print(json.dumps(build(payload,version,args.output,executable(args.wix),executable(args.nsis),executable(args.seven_zip)),indent=2))

if __name__=='__main__': main()
