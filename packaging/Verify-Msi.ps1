$ErrorActionPreference='Stop'
$base=Split-Path $PSScriptRoot -Parent
$path=Join-Path $base 'target\package\VivoFn-Setup-x64.msi'
$check=Join-Path $base 'target\verify-msi'
New-Item -ItemType Directory -Path $check -Force | Out-Null
if(!('VivoFn.Check' -as [type])){
    Add-Type -Name Check -Namespace VivoFn -MemberDefinition @"
[System.Runtime.InteropServices.DllImport("msi.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode,ExactSpelling=true)]
public static extern uint MsiVerifyPackageW(string path);
[System.Runtime.InteropServices.DllImport("msi.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode,ExactSpelling=true)]
public static extern uint MsiOpenDatabaseW(string path, System.IntPtr options, out uint db);
[System.Runtime.InteropServices.DllImport("msi.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode,ExactSpelling=true)]
public static extern uint MsiDatabaseOpenViewW(uint db,string sql,out uint view);
[System.Runtime.InteropServices.DllImport("msi.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode,ExactSpelling=true)]
public static extern uint MsiViewExecute(uint view,uint rec);
[System.Runtime.InteropServices.DllImport("msi.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode,ExactSpelling=true)]
public static extern uint MsiViewFetch(uint view,out uint rec);
[System.Runtime.InteropServices.DllImport("msi.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode,ExactSpelling=true)]
public static extern uint MsiRecordReadStream(uint rec,uint field,byte[] data,ref uint length);
[System.Runtime.InteropServices.DllImport("msi.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode,ExactSpelling=true)]
public static extern uint MsiCloseHandle(uint handle);
[System.Runtime.InteropServices.DllImport("msi.dll",ExactSpelling=true)]
public static extern uint MsiCreateRecord(uint count);
[System.Runtime.InteropServices.DllImport("msi.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode,ExactSpelling=true)]
public static extern uint MsiRecordSetStringW(uint rec, uint field, string value);
"@
}
function Assert-MsiResult([uint32]$Code){if($Code){throw "Windows Installer error $Code"}}
function Assert-ServiceUpgrade([string]$Package) {
    $installer=New-Object -ComObject WindowsInstaller.Installer
    $database=$installer.OpenDatabase($Package,0)
    try {
        $sequence=$database.OpenView('SELECT * FROM InstallExecuteSequence ORDER BY Sequence')
        $sequence.Execute()
        $actual=@()
        while($entry=$sequence.Fetch()) {
            $actual+=$entry.StringData(1)
        }
        $sequence.Close()
        $last=-1
        foreach($step in 'InstallInitialize','StopServices','WaitForDesktop','InstallExecute','RemoveExistingProducts','InstallFiles','InstallServices','StartServices','InstallFinalize','StartDesktop') {
            $index=[array]::IndexOf($actual,$step)
            if($index -le $last){throw "Missing or misordered MSI action $step"}
            $last=$index
        }
        $control=$database.OpenView("SELECT * FROM ServiceControl WHERE Name='VivoFn'")
        $control.Execute()
        $entry=$control.Fetch()
        if(!$entry -or $entry.IntegerData(3) -ne 163 -or $entry.IntegerData(5) -ne 1){
            throw 'Expected synchronous stop on install/uninstall and automatic start on install'
        }
        $control.Close()
        # A malformed ProductCode passes MsiVerifyPackage but fails with 1603
        # at InstallFinalize, after the old version has been removed.
        foreach($name in 'ProductCode','UpgradeCode') {
            $property=$database.OpenView("SELECT * FROM Property WHERE Property='$name'")
            $property.Execute()
            $entry=$property.Fetch()
            $value=if($entry){$entry.StringData(2)}
            $property.Close()
            if($value -cnotmatch '^\{[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}\}$'){throw "Invalid $name '$value'"}
            Write-Host "$name $value"
        }
    } finally {
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($database)
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer)
    }
    Write-Host 'Service shutdown and upgrade sequence verified.'
}
Assert-MsiResult ([VivoFn.Check]::MsiVerifyPackageW($path))
Assert-ServiceUpgrade $path
[uint32]$db=0
[uint32]$view=0
[uint32]$rec=0
$maintenance=Join-Path $check 'maintenance.exe'
$cab=Join-Path $check 'payload.cab'
try {
    Assert-MsiResult ([VivoFn.Check]::MsiOpenDatabaseW($path,[IntPtr]::Zero,[ref]$db))
    # Regression test for error 2228. Reproduce the AppSearch SELECT in
    # the install log. A raw registry lookup must yield ERROR_NO_MORE_ITEMS.
    $sql='SELECT FileName, MinVersion, MaxVersion, MinSize, MaxSize, MinDate, MaxDate, Languages FROM Signature WHERE Signature = ?'
    [uint32]$argsRecord=[VivoFn.Check]::MsiCreateRecord(1)
    try {
        Assert-MsiResult ([VivoFn.Check]::MsiRecordSetStringW($argsRecord,1,'BoardName'))
        Assert-MsiResult ([VivoFn.Check]::MsiDatabaseOpenViewW($db,$sql,[ref]$view))
        Assert-MsiResult ([VivoFn.Check]::MsiViewExecute($view,$argsRecord))
        $result=[VivoFn.Check]::MsiViewFetch($view,[ref]$rec)
        if($result -ne 259){throw "Unexpected Signature result for BoardName ($result)"}
        Write-Host 'AppSearch Signature query passed for the raw BoardName lookup.'
    } finally {
        if($view){[void][VivoFn.Check]::MsiCloseHandle($view);$view=0}
        if($argsRecord){[void][VivoFn.Check]::MsiCloseHandle($argsRecord)}
    }
    $streams=@{
        "SELECT * FROM _Streams WHERE Name='VivoFn.cab'"=$cab
        "SELECT * FROM Binary WHERE Name='VivoFnMaintenance'"=$maintenance
    }
    foreach($item in $streams.GetEnumerator()){
        Assert-MsiResult ([VivoFn.Check]::MsiDatabaseOpenViewW($db,$item.Key,[ref]$view))
        Assert-MsiResult ([VivoFn.Check]::MsiViewExecute($view,0))
        Assert-MsiResult ([VivoFn.Check]::MsiViewFetch($view,[ref]$rec))
        $output=[IO.File]::Create($item.Value)
        try {
            $bytes=New-Object byte[] 65536
            do {
                [uint32]$count=$bytes.Length
                Assert-MsiResult ([VivoFn.Check]::MsiRecordReadStream($rec,2,$bytes,[ref]$count))
                $output.Write($bytes,0,$count)
            } while($count -gt 0)
        } finally {$output.Dispose()}
        [void][VivoFn.Check]::MsiCloseHandle($rec)
        [void][VivoFn.Check]::MsiCloseHandle($view)
        $rec=0
        $view=0
    }
} finally {
    foreach($h in $rec,$view,$db){if($h){[void][VivoFn.Check]::MsiCloseHandle($h)}}
}
$payload=Join-Path $check 'unpacked.exe'
& "$env:SystemRoot\System32\expand.exe" $cab $payload
if($LASTEXITCODE -ne 0){throw 'Cabinet could not be expanded'}
if((Get-FileHash $maintenance).Hash -ne (Get-FileHash $payload).Hash){
    throw "Maintenance helper does not match installed executable"
}
if((Get-FileHash $payload).Hash -ne (Get-FileHash (Join-Path $base 'target\release\vivofn.exe')).Hash){
    throw "Embedded executable does not match release build"
}
Write-Host 'Windows Installer recognizes the MSI. Embedded executable verified.'
