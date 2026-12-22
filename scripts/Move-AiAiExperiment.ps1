# Run from PowerShell after quitting AiAi. No elevation required for user-writable folders.
$ErrorActionPreference = 'Stop'
$source = 'E:\workspace\release020\Search Preview'
$destination = 'E:\AiAI launcher'
$developer = 'E:\workspace\release020\repo\src-tauri\target\release'
$lock = 'E:\workspace\release020\.aiai-pair.lock'
$gate = [IO.File]::Open($lock, 'CreateNew', 'ReadWrite', 'None')
try {
    foreach ($dir in @($source, $destination, $developer)) {
        $current = Get-Item -LiteralPath $dir -Force
        if (!$current.PSIsContainer -or $current.FullName -ne $dir) { throw "Unexpected directory: $dir" }
        while ($null -ne $current) {
            if ($current.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Linked directory: $dir" }
            $current = $current.Parent
        }
    }
    if (Get-ChildItem -LiteralPath $destination -Force) { throw "Destination must be empty. Nothing moved." }
    if (Get-ChildItem -LiteralPath $source -Force -Recurse -Attributes ReparsePoint) { throw "Source contains a link. Nothing moved." }
    foreach ($name in @('aiai-launcher.exe','AIAI-BUILD.json')) {
        if ((Get-FileHash -LiteralPath "$developer\$name").Hash -ne (Get-FileHash -LiteralPath "$source\$name").Hash) {
            throw "Developer and experiment copies differ: $name"
        }
    }
    $expected = (Get-Content -LiteralPath "$source\AIAI-BUILD.json" -Raw | ConvertFrom-Json).sha256
    if ((Get-FileHash -LiteralPath "$source\aiai-launcher.exe").Hash -ne $expected) { throw 'Incorrect launcher checksum.' }
    $probe = [IO.File]::Open("$source\aiai-launcher.exe",'Open','Read','None')
    $probe.Dispose()
    $utf8 = [Text.UTF8Encoding]::new($false,$true)
    $original = [IO.File]::ReadAllBytes("$source\config.toml")
    $text = $utf8.GetString($original)
    $updated = [regex]::Replace($text, '(?m)^([ \t]*(?:server_exe|models_dir|logs_dir|cache_dir|model_path)[ \t]*=[ \t]*'')'+[regex]::Escape($source)+'(?=\\)', ('$1'+$destination))
    $updated = [regex]::Replace($updated, '(?m)^([ \t]*(?:server_exe|models_dir|logs_dir|cache_dir|model_path)[ \t]*=[ \t]*")'+[regex]::Escape($source.Replace('\','\\'))+'(?=\\\\)', ('$1'+$destination.Replace('\','\\')))
    if ($updated -match 'release020[\\/]+Search Preview') { throw 'Unexpected old paths in config. Nothing moved.' }
    $moved = [Collections.Generic.List[string]]::new()
    $configTouched = $false
    try {
        $items = @(Get-ChildItem -LiteralPath $source -Force)
        foreach ($item in $items) {
            if ($item.FullName -ne (Join-Path $source $item.Name)) { throw 'Unexpected source path.' }
            $target = Join-Path $destination $item.Name
            if ($item.PSIsContainer) { [IO.Directory]::Move($item.FullName,$target) }
            else { [IO.File]::Move($item.FullName,$target) }
            $moved.Add($item.Name)
        }
        $configTouched = $true
        [IO.File]::WriteAllText("$destination\config.toml",$updated,$utf8)
        if ([IO.File]::ReadAllText("$destination\config.toml",$utf8) -cne $updated) { throw 'Config verification failed.' }
        if (!(Test-Path -LiteralPath "$destination\llama-cpp-rocm\llama-server.exe" -PathType Leaf)) { throw 'Missing runtime.' }
        if ((Get-FileHash -LiteralPath "$destination\aiai-launcher.exe").Hash -ne $expected) { throw 'Checksum mismatch.' }
        if (Get-ChildItem -LiteralPath $source -Force) { throw 'Source changed during move.' }
    } catch {
        $problem = $_
        if ($configTouched) { [IO.File]::WriteAllBytes("$destination\config.toml",$original) }
        $moved.Reverse()
        foreach ($name in $moved) {
            $from = Join-Path $destination $name
            $to = Join-Path $source $name
            if ([IO.Directory]::Exists($from)) { [IO.Directory]::Move($from,$to) }
            else { [IO.File]::Move($from,$to) }
        }
        throw $problem
    }
    Write-Output "Verified: $destination\aiai-launcher.exe"
    Write-Output "SHA-256: $expected"
} finally {
    $gate.Dispose()
    [IO.File]::Delete($lock)
}
