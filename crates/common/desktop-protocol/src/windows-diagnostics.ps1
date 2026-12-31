# Read-only, bounded probes of a Windows guest, run on demand through authenticated exec. It prints
# one JSON document; what a probe cannot read is an error of its section and not of the report.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$sections = [System.Collections.Generic.List[object]]::new()
function Section([string]$name, [scriptblock]$probe) {
    $text = ''; $failure = $null; $truncated = $false
    try {
        $found = @(& $probe)
        if (@($found | Where-Object { $_ -isnot [string] }).Count -eq 0) {
            $text = $found -join "`n"
        } else {
            $text = ($found | Out-String -Width 240)
        }
    } catch {
        $failure = [string]$_.Exception.Message
        if ($failure.Length -gt 2048) { $failure = $failure.Substring(0, 2048) }
    }
    if ($text.Length -gt 32768) { $text = $text.Substring(0, 32768); $truncated = $true }
    $sections.Add([ordered]@{ name = $name; output = $text; error = $failure; truncated = $truncated })
}
Section 'os' {
    Get-CimInstance Win32_OperatingSystem -OperationTimeoutSec 5 |
        Select-Object Caption, Version, BuildNumber, LastBootUpTime, LocalDateTime
}
Section 'services' {
    $names = 'AgentRunGuestAgent', 'TermService', 'SessionEnv', 'UmRdpService', 'Dhcp', 'sshd', 'WinRM'
    Get-Service -Name $names -ErrorAction SilentlyContinue | Select-Object Name, Status, StartType
}
Section 'sessions' {
    & "$env:SystemRoot\System32\qwinsta.exe"
    if ($LASTEXITCODE -ne 0) { "qwinsta ended with status $LASTEXITCODE" }
    Get-Process explorer, LogonUI, winlogon, dwm -ErrorAction SilentlyContinue |
        Select-Object -First 64 Name, Id, SessionId
}
Section 'network' {
    Get-NetIPConfiguration | Select-Object -First 16 InterfaceAlias, InterfaceIndex, IPv4Address,
        IPv6Address, IPv4DefaultGateway, IPv6DefaultGateway, DNSServer | Format-List
}
Section 'devices' {
    Get-CimInstance Win32_PnPEntity -OperationTimeoutSec 5 |
        Where-Object { $_.PNPDeviceID -like 'PCI\VEN_1AF4*' } |
        Select-Object -First 32 Name, Status, ConfigManagerErrorCode, PNPDeviceID
}
$logs = @(
    'System'
    'Application'
    'Microsoft-Windows-Winlogon/Operational'
    'Microsoft-Windows-User Profile Service/Operational'
    'Microsoft-Windows-TerminalServices-LocalSessionManager/Operational'
    'Microsoft-Windows-TerminalServices-RemoteConnectionManager/Operational'
    'Microsoft-Windows-RemoteDesktopServices-RdpCoreTS/Operational'
)
foreach ($log in $logs) {
    Section $log {
        Get-WinEvent -LogName $log -MaxEvents 20 -ErrorAction Stop | ForEach-Object {
            $message = [string]$_.Message
            if ($message.Length -gt 1024) { $message = $message.Substring(0, 1024) }
            [ordered]@{
                time = $_.TimeCreated.ToUniversalTime().ToString('o'); id = $_.Id
                record = $_.RecordId; provider = $_.ProviderName; message = $message
            } | ConvertTo-Json -Compress
        }
    }
}
[ordered]@{
    version = 1; collected_utc = [DateTime]::UtcNow.ToString('o'); sections = @($sections.ToArray())
} | ConvertTo-Json -Depth 5 -Compress
