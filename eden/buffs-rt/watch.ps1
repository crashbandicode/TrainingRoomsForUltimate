#requires -Version 7
# Emit each row receipt's status once it lands on the Eden host; end when the controller unit stops.
param([Parameter(Mandatory)][string]$Label, [string]$Ssh = 'intpa@ubuntu-xps.lan')
$rows = 'boot bridge training-route buffs-fixture rt-lra rt-tech rt-eggs-off rt-btt rt-gte rt-real-load rt-mash room rt-lobby'
$probe = "cd /home/intpa/eden-runs/$Label/out 2>/dev/null && for f in $rows; do [ -f `$f.json ] && python3 -c " +
    "'import json,sys; d=json.load(open(sys.argv[1])); print(sys.argv[1][:-5], d.get(""status""), str(d.get(""error"") or """")[:200])' `$f.json; done"
$seen = @{}
while ($true) {
    $out = & ssh -o BatchMode=yes -o ConnectTimeout=10 $Ssh $probe 2>$null
    foreach ($line in @($out)) {
        $id = "$line".Split(' ')[0]
        if ($id -and $seen[$id] -ne "$line") { $seen[$id] = "$line"; "row $line" }
    }
    $state = (& systemctl --user show "eden-go-$Label" --property=ActiveState --value 2>$null)
    if (-not $seen.Count -and $state -ne 'active') { Start-Sleep -Seconds 5; $state = (& systemctl --user show "eden-go-$Label" --property=ActiveState --value 2>$null) }
    if ($state -ne 'active' -and $state -ne 'activating') { "controller unit $state"; break }
    Start-Sleep -Seconds 40
}
