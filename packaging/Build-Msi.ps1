param([switch]$SkipBuild,[string]$ReleaseTag)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
Set-Location -LiteralPath $root
$env:Path="$env:USERPROFILE\.cargo\bin;$env:Path"
$version=([regex]::Match((Get-Content Cargo.toml -Raw),'(?m)^version = "([0-9.]+)"')).Groups[1].Value
if($version -notmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'){throw 'Expected a numeric X.Y.Z Cargo version'}
if($ReleaseTag -and $ReleaseTag -cne "v$version"){throw "Release tag $ReleaseTag does not match Cargo version v$version"}
$v=[version]$version
if($v.Major -gt 255 -or $v.Minor -gt 255 -or $v.Build -gt 65535){throw 'Version exceeds Windows Installer limits'}
if(!$SkipBuild){
    & cargo test --offline --locked
    if($LASTEXITCODE){throw 'Rust tests failed'}
    & cargo build --release --offline --locked
    if($LASTEXITCODE){throw 'Rust build failed'}
}
$dist=Join-Path $root 'target\package'
$work=Join-Path $root 'target\installer'
New-Item -ItemType Directory -Path $dist,$work -Force | Out-Null
$msi=Join-Path $dist 'VivoFn-Setup-x64.msi'
$exe=Join-Path $root 'target\release\vivofn.exe'
$cab=Join-Path $work 'VivoFn.cab'
$token=[guid]::NewGuid().ToString('N')
$tmp=Join-Path $work "$token.msi"
$upgrade='{83925C8A-D35F-4197-BB82-8A764E5D9E3A}'
# Preserve the existing 0.6.3 identity. Future versions use a unique 8+8+16 bit suffix.
$product=if($version -eq '0.6.3'){
    '{B13EC6E3-CA58-4F43-AECE-31B005CE0603}'
}else{
    # Add the closing brace separately. Windows PowerShell reads {2:X4}}} as the
    # format "X4}" and writes that text into the GUID instead of the number.
    '{B13EC6E3-CA58-4F43-AECE-31B1'+('{0:X2}{1:X2}{2:X4}' -f $v.Major,$v.Minor,$v.Build)+'}'
}
$component='{29738C9D-9D71-45A6-BC23-579E990D627F}'
Copy-Item -LiteralPath $exe -Destination (Join-Path $work 'VivoFnBin') -Force
Push-Location $work
try{
    & makecab.exe /D CompressionType=MSZIP VivoFnBin VivoFn.cab
    if($LASTEXITCODE){throw 'makecab failed'}
}finally{Pop-Location}

$wi=New-Object -ComObject WindowsInstaller.Installer
function Invoke-MsiMember($obj,[string]$member,[object[]]$params=@(),$op='InvokeMethod'){
    for($n=0;$n -lt $params.Length;$n++){if($null -ne $params[$n]){$params[$n]=$params[$n].PSObject.BaseObject}}
    $obj.GetType().InvokeMember($member,$op,$null,$obj,$params)
}
$db=Invoke-MsiMember $wi 'OpenDatabase' @($tmp,3)
function Invoke-MsiSql([string]$sql,$rec=$null) {
    try{
        $view=Invoke-MsiMember $db 'OpenView' @($sql)
        if($null -ne $rec){Invoke-MsiMember $view 'Execute' @($rec)}
        else { Invoke-MsiMember $view 'Execute' }
        Invoke-MsiMember $view 'Close'
    }catch{throw "MSI query failed $sql $($_.Exception.Message)"}
}
function Add-MsiRow([string]$table,[object[]]$values){
    $r=Invoke-MsiMember $wi 'CreateRecord' @($values.Length)
    $marks=@()
    for($i=0;$i -lt $values.Length;$i++){
        $v=$values[$i]
        if($null -ne $v) {
            $field=if($v -is [int]){'IntegerData'}else{'StringData'}
            Invoke-MsiMember $r $field @(($i+1),$v) 'SetProperty'
        }
        $marks+='?'
    }
    $names=$script:columns[$table]
    Invoke-MsiSql ('INSERT INTO '+[char]96+$table+[char]96+' ('+$names+') VALUES ('+($marks -join ',')+')') $r
}
$script:columns=@{}
function New-MsiTable([string]$table,[string]$layout,[string]$key){
    $names=@()
    $defs=foreach($spec in ($layout -split ',')){
        $fields=$spec.Trim() -split ' ',2
        $quoted=([string][char]96)+$fields[0]+[char]96
        $names+=$quoted
        $quoted+' '+$fields[1]
    }
    $script:columns[$table]=$names -join ','
    $pk=(($key -split ',')|ForEach-Object {([string][char]96)+$_+[char]96}) -join ','
    Invoke-MsiSql ('CREATE TABLE '+[char]96+$table+[char]96+' ('+($defs -join ',')+' PRIMARY KEY '+$pk+')')
}
New-MsiTable Property 'Property CHAR(72) NOT NULL,Value CHAR(0) NOT NULL LOCALIZABLE' Property
New-MsiTable Directory 'Directory CHAR(72) NOT NULL,Directory_Parent CHAR(72),DefaultDir CHAR(255) NOT NULL LOCALIZABLE' Directory
New-MsiTable Component 'Component CHAR(72) NOT NULL,ComponentId CHAR(38),Directory_ CHAR(72) NOT NULL,Attributes SHORT NOT NULL,Condition CHAR(255),KeyPath CHAR(72)' Component
New-MsiTable Feature 'Feature CHAR(38) NOT NULL,Feature_Parent CHAR(38),Title CHAR(64) LOCALIZABLE,Description CHAR(255) LOCALIZABLE,Display SHORT,Level SHORT NOT NULL,Directory_ CHAR(72),Attributes SHORT NOT NULL' Feature
New-MsiTable FeatureComponents 'Feature_ CHAR(38) NOT NULL,Component_ CHAR(72) NOT NULL' 'Feature_,Component_'
New-MsiTable File 'File CHAR(72) NOT NULL,Component_ CHAR(72) NOT NULL,FileName CHAR(255) NOT NULL LOCALIZABLE,FileSize LONG NOT NULL,Version CHAR(72),Language CHAR(20),Attributes SHORT,Sequence SHORT NOT NULL' File
New-MsiTable Media 'DiskId SHORT NOT NULL,LastSequence SHORT NOT NULL,DiskPrompt CHAR(64) LOCALIZABLE,Cabinet CHAR(255),VolumeLabel CHAR(32),Source CHAR(72)' DiskId
New-MsiTable ServiceInstall 'ServiceInstall CHAR(72) NOT NULL,Name CHAR(255) NOT NULL,DisplayName CHAR(255) LOCALIZABLE,ServiceType LONG NOT NULL,StartType LONG NOT NULL,ErrorControl LONG NOT NULL,LoadOrderGroup CHAR(255),Dependencies CHAR(255),StartName CHAR(255),Password CHAR(255),Arguments CHAR(255),Component_ CHAR(72) NOT NULL,Description CHAR(255) LOCALIZABLE' ServiceInstall
New-MsiTable ServiceControl 'ServiceControl CHAR(72) NOT NULL,Name CHAR(255) NOT NULL,Event SHORT NOT NULL,Arguments CHAR(255),Wait SHORT,Component_ CHAR(72) NOT NULL' ServiceControl
New-MsiTable Registry 'Registry CHAR(72) NOT NULL,Root SHORT NOT NULL,Key CHAR(255) NOT NULL LOCALIZABLE,Name CHAR(255) LOCALIZABLE,Value CHAR(0) LOCALIZABLE,Component_ CHAR(72) NOT NULL' Registry
New-MsiTable Shortcut 'Shortcut CHAR(72) NOT NULL,Directory_ CHAR(72) NOT NULL,Name CHAR(128) NOT NULL LOCALIZABLE,Component_ CHAR(72) NOT NULL,Target CHAR(72) NOT NULL,Arguments CHAR(255),Description CHAR(255) LOCALIZABLE,Hotkey SHORT,Icon_ CHAR(72),IconIndex SHORT,ShowCmd SHORT,WkDir CHAR(72),DisplayResourceDLL CHAR(255),DisplayResourceId SHORT,DescriptionResourceDLL CHAR(255),DescriptionResourceId SHORT' Shortcut
New-MsiTable LaunchCondition 'Condition CHAR(255) NOT NULL,Description CHAR(255) NOT NULL LOCALIZABLE' Condition
# AppSearch opens Signature even for raw registry values. BoardName must
# have no file signature, so keep this table present and empty.
New-MsiTable Signature 'Signature CHAR(72) NOT NULL,FileName CHAR(255) NOT NULL,MinVersion CHAR(20),MaxVersion CHAR(20),MinSize LONG,MaxSize LONG,MinDate LONG,MaxDate LONG,Languages CHAR(255)' Signature
New-MsiTable CompLocator 'Signature_ CHAR(72) NOT NULL,ComponentId CHAR(38) NOT NULL,Type SHORT' Signature_
New-MsiTable IniLocator 'Signature_ CHAR(72) NOT NULL,FileName CHAR(255) NOT NULL,Section CHAR(96) NOT NULL,Key CHAR(128) NOT NULL,Field SHORT,Type SHORT' Signature_
New-MsiTable DrLocator 'Signature_ CHAR(72) NOT NULL,Parent CHAR(72),Path CHAR(255),Depth SHORT' 'Signature_,Parent,Path'
New-MsiTable AppSearch 'Property CHAR(72) NOT NULL,Signature_ CHAR(72) NOT NULL' 'Property,Signature_'
New-MsiTable RegLocator 'Signature_ CHAR(72) NOT NULL,Root SHORT NOT NULL,Key CHAR(255) NOT NULL,Name CHAR(255),Type SHORT' Signature_
New-MsiTable Upgrade 'UpgradeCode CHAR(38) NOT NULL,VersionMin CHAR(20),VersionMax CHAR(20),Language CHAR(255),Attributes LONG NOT NULL,Remove CHAR(255),ActionProperty CHAR(72) NOT NULL' 'UpgradeCode,VersionMin,VersionMax,Language,Attributes'
New-MsiTable Binary 'Name CHAR(72) NOT NULL,Data OBJECT NOT NULL' Name
New-MsiTable CustomAction 'Action CHAR(72) NOT NULL,Type SHORT NOT NULL,Source CHAR(72),Target CHAR(255),ExtendedType LONG' Action
New-MsiTable InstallExecuteSequence 'Action CHAR(72) NOT NULL,Condition CHAR(255),Sequence SHORT' Action
$properties=@{
    ProductName='VivoFn'; ProductVersion=$version; Manufacturer='dvgamerr-app'
    ProductCode=$product; UpgradeCode=$upgrade; ProductLanguage='1033'; ALLUSERS='1'
    # ServiceControl owns shutdown. Restart Manager cannot close the 0.6.1 listener.
    MSIRESTARTMANAGERCONTROL='Disable'
    ARPNOMODIFY='1'; INSTALLLEVEL='1'; LIMITUI='1'; MsiLogging='iwearmo'
    SecureCustomProperties='VIVOBOARD;OLDVIVO;NEWVIVO'
}
foreach($item in $properties.GetEnumerator()){Add-MsiRow Property @($item.Key,$item.Value)}
Add-MsiRow Directory @('TARGETDIR',$null,'SourceDir')
Add-MsiRow Directory @('ProgramFiles64Folder','TARGETDIR','.')
Add-MsiRow Directory @('INSTALLDIR','ProgramFiles64Folder','VivoFn')
Add-MsiRow Directory @('ProgramMenuFolder','TARGETDIR','.')
Add-MsiRow Component @('VivoFnCore',$component,'INSTALLDIR',256,$null,'VivoFnBin')
Add-MsiRow Feature @('Main',$null,'VivoFn','Windows service and desktop hotkey agent',1,1,'INSTALLDIR',0)
Add-MsiRow FeatureComponents @('Main','VivoFnCore')
Add-MsiRow File @('VivoFnBin','VivoFnCore','VivoFn.exe',[int](Get-Item $exe).Length,$null,$null,16384,1)
Add-MsiRow Media @(1,1,$null,'#VivoFn.cab',$null,$null)
Add-MsiRow ServiceInstall @('VivoFnSvc','VivoFn','VivoFn Hotkeys',16,2,32769,$null,'Winmgmt[~][~]',$null,$null,'--service','VivoFnCore','Initializes K6500ZE firmware hotkeys at boot and after resume.')
Add-MsiRow ServiceControl @('ControlVivoFn','VivoFn',163,$null,1,'VivoFnCore')
Add-MsiRow Registry @('VivoFnRun',2,'Software\Microsoft\Windows\CurrentVersion\Run','VivoFn','"[#VivoFnBin]" --agent','VivoFnCore')
Add-MsiRow Shortcut @('VivoFnStatus','ProgramMenuFolder','VIVOSTAT|VivoFn Status','VivoFnCore','[#VivoFnBin]','--info','Show service and device status',$null,$null,$null,1,'INSTALLDIR',$null,$null,$null,$null)
Add-MsiRow Shortcut @('VivoFnAgent','ProgramMenuFolder','VIVOFN|VivoFn','VivoFnCore','[#VivoFnBin]','--agent','Start the desktop hotkey agent',$null,$null,$null,1,'INSTALLDIR',$null,$null,$null,$null)
Add-MsiRow RegLocator @('BoardName',2,'HARDWARE\DESCRIPTION\System\BIOS','BaseBoardProduct',18)
Add-MsiRow AppSearch @('VIVOBOARD','BoardName')
Add-MsiRow LaunchCondition @('Installed OR (VersionNT64 AND VIVOBOARD ~= "K6500ZE")','VivoFn requires an ASUS Vivobook K6500ZE and Windows x64.')
Add-MsiRow Upgrade @($upgrade,'0.0.0',$version,$null,256,$null,'OLDVIVO')
Add-MsiRow Upgrade @($upgrade,$version,$null,$null,2,$null,'NEWVIVO')
Add-MsiRow LaunchCondition @('Installed OR NOT NEWVIVO','A newer version of VivoFn is installed.')
# Run the embedded helper synchronously in the installation transaction.
# It only handles an orphaned listener at the fixed installed path after SCM stop.
$r=Invoke-MsiMember $wi 'CreateRecord' @(1)
Invoke-MsiMember $r 'SetStream' @(1,$exe)
Invoke-MsiSql 'INSERT INTO `Binary` (`Name`, `Data`) VALUES (''VivoFnMaintenance'', ?)' $r
Add-MsiRow CustomAction @('WaitForDesktop',3074,'VivoFnMaintenance','--after-service-stop',$null)
Add-MsiRow CustomAction @('StartDesktop',210,'VivoFnBin','--agent',$null)
$sequence=[ordered]@{
    FindRelatedProducts=25; AppSearch=50; LaunchConditions=100; CostInitialize=800
    FileCost=900; CostFinalize=1000; InstallValidate=1400; InstallInitialize=1500
    # Execute StopServices before entering the nested uninstall of an older MSI.
    StopServices=1510; WaitForDesktop=1520; InstallExecute=1530
    RemoveExistingProducts=1540; ProcessComponents=1600; UnpublishFeatures=1800
    DeleteServices=2000; RemoveRegistryValues=2600
    RemoveShortcuts=3200; RemoveFiles=3500; InstallFiles=4000; CreateShortcuts=4500
    WriteRegistryValues=5000; InstallServices=5800; StartServices=5900; RegisterUser=6000
    RegisterProduct=6100; PublishFeatures=6300; PublishProduct=6400; InstallFinalize=6600
    StartDesktop=6700
}
foreach($item in $sequence.GetEnumerator()){
    $condition=switch($item.Key){
        'StartDesktop' {'NOT Installed AND NOT REMOVE AND UILevel >= 3'}
        'WaitForDesktop' {'OLDVIVO OR (Installed AND REMOVE~="ALL")'}
        'InstallExecute' {'OLDVIVO'}
        'RemoveExistingProducts' {'OLDVIVO'}
        default {$null}
    }
    Add-MsiRow InstallExecuteSequence @($item.Key,$condition,$item.Value)
}
$r=Invoke-MsiMember $wi 'CreateRecord' @(1)
Invoke-MsiMember $r 'SetStream' @(1,$cab)
Invoke-MsiSql 'INSERT INTO `_Streams` (`Name`, `Data`) VALUES (''VivoFn.cab'', ?)' $r
$summary=Invoke-MsiMember $db 'SummaryInformation' @(12) 'GetProperty'
$fields=@{2='Installation Database';3='VivoFn';4='dvgamerr-app';7='x64;1033';9=([guid]::NewGuid().ToString('B').ToUpperInvariant());14=500;15=2;18='VivoFn packaging';19=2}
foreach($f in $fields.GetEnumerator()){Invoke-MsiMember $summary 'Property' @($f.Key,$f.Value) 'SetProperty'}
Invoke-MsiMember $summary 'Persist'
Invoke-MsiMember $db 'Commit'
[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($summary)
[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($db)
[GC]::Collect()
[GC]::WaitForPendingFinalizers()
Copy-Item -LiteralPath $tmp -Destination $msi -Force
& (Join-Path $PSScriptRoot 'Verify-Msi.ps1')
$checksum=(Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash.ToLowerInvariant()+'  VivoFn-Setup-x64.msi'
[IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS'),$checksum+[char]10,[Text.Encoding]::ASCII)
Get-Item $msi | Select-Object FullName,Length
