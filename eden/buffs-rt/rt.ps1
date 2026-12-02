#requires -Version 7
# buffs-rt Eden boot helpers (from rewrite-rebuild/tr/v0.2.0/smoke/scripts/smoke.ps1, rb-tr; Linux host, one Eden,
# one boot, no film). Actions: packet, packet-gate, go, peek, down, collect.
param(
    [Parameter(Mandatory)][ValidateSet('packet', 'packet-gate', 'go', 'peek', 'down', 'collect')][string]$Action,
    [string]$Label,
    [ValidateSet('xps', 'yoga')][string]$EdenHost = 'xps',
    [string]$Commit,
    [string]$Nro,
    [int]$Lines = 14
)
$ErrorActionPreference = 'Stop'
$s = '/home/intpa/smash-training-lobby/artifacts/phase23/buffs-refactor/buffs-rt/eden'
$tool = '/home/intpa/ssbu-mod-playbook/tools/eden-test/eden_test.py'
New-Item -ItemType Directory -Force "$s/tmp", "$s/nro" | Out-Null
$env:TMPDIR = "$s/tmp"
function Out-Short { process { "$_".Substring(0, [Math]::Min(300, "$_".Length)) } }
switch ($Action) {
    'packet' {
        Copy-Item -Force $Nro "$s/nro/libtraining_rooms.nro"
        & /usr/bin/python3 -I -B "$s/make_packet.py" $Commit "$s/nro/libtraining_rooms.nro"
    }
    'packet-gate' {
        foreach ($m in 'up-check', 'dry-run') {
            $raw = & /usr/bin/python3 -I -B /home/intpa/ssbu-mod-playbook/tools/eden-runner/runner.py $m "$s/packet/rows.json" --out "$s/gate-packet" 2>&1
            $code = $LASTEXITCODE
            try {
                $r = ($raw -join "`n") | ConvertFrom-Json
                "== $m exit $code result=$($r.result) packet_gate=$($r.packet_gate.result) sha=$($r.manifest_sha256)"
                $r.errors | ForEach-Object { "  E: $_" }
                $r.packet_gate.errors | ForEach-Object { "  PG-E: $_" }
                $r.packet_gate.warnings | ForEach-Object { "  PG-W: $_" }
            } catch {
                "== $m exit $code (not JSON)"
                ($raw -join "`n").Substring(0, [Math]::Min(4000, ($raw -join "`n").Length))
            }
        }
    }
    'go' {
        & /usr/bin/python3 -I -B $tool go --host $EdenHost --label $Label --owner "Claude buffs-rt/$Label" `
            --nro "$s/nro/libtraining_rooms.nro" --rows "$s/packet" `
            --from "/home/intpa/eden-runs/_eden-test/stage/$Label/base-$Label.json" --detach 2>&1 |
            Where-Object { "$_" -notmatch 'X11 forwarding' } | Out-Short
        "exit $LASTEXITCODE"
    }
    'peek' {
        & /usr/bin/python3 -I -B $tool peek --label $Label 2>&1 | Where-Object { "$_" -notmatch 'X11 forwarding' } |
            Select-Object -Last $Lines | Out-Short
    }
    'down' {
        & /usr/bin/python3 -I -B $tool remote --host $EdenHost --label $Label down 2>&1 |
            Where-Object { "$_" -notmatch 'X11 forwarding|^\$ (ssh|scp) ' } | Select-Object -Last 30 | Out-Short
        "exit $LASTEXITCODE"
    }
    'collect' {
        & /usr/bin/python3 -I -B $tool collect --host $EdenHost --label $Label --to "$s/run" 2>&1 |
            Where-Object { "$_" -notmatch 'X11 forwarding|^\$ (ssh|scp) ' } | Select-Object -Last 15 | Out-Short
        "exit $LASTEXITCODE"
    }
}
