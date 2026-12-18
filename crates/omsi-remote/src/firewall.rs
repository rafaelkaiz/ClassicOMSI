use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FirewallState {
    Unknown,
    Open,
    Blocked,
    Asking,
    Setting,
    MacBlocked,
    Firewalld,
    Ufw,
}

pub struct Opening {
    what: &'static str,
    rule: &'static str,
    protocol: &'static str,
    remote: &'static str,
    range: Option<(u16, u16)>,
    state: AtomicU8,
}

pub static COCKPIT: Opening = Opening::new(
    "remote cockpit",
    "ClassicOMSI, allowed from the game",
    "TCP",
    "LocalSubnet",
    None,
);

impl Opening {
    pub const fn new(
        what: &'static str,
        rule: &'static str,
        protocol: &'static str,
        remote: &'static str,
        range: Option<(u16, u16)>,
    ) -> Opening {
        Opening {
            what,
            rule,
            protocol,
            remote,
            range,
            state: AtomicU8::new(FirewallState::Unknown as u8),
        }
    }

    pub fn ports(&self, port: u16) -> (u16, u16) {
        self.range.unwrap_or((port, port))
    }

    pub fn state(&self) -> FirewallState {
        match self.state.load(Ordering::Relaxed) {
            1 => FirewallState::Open,
            2 => FirewallState::Blocked,
            3 => FirewallState::Asking,
            4 => FirewallState::Setting,
            5 => FirewallState::MacBlocked,
            6 => FirewallState::Firewalld,
            7 => FirewallState::Ufw,
            _ => FirewallState::Unknown,
        }
    }

    pub fn check(&'static self, ip: &str, port: u16) {
        if self
            .state
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |s| {
                (s != FirewallState::Asking as u8).then_some(FirewallState::Unknown as u8)
            })
            .is_ok()
        {
            self.spawn(false, ip, port);
        }
    }

    pub fn allow(&'static self, ip: &str, port: u16) {
        if self
            .state
            .swap(FirewallState::Asking as u8, Ordering::Relaxed)
            != FirewallState::Asking as u8
        {
            self.spawn(true, ip, port);
        }
    }

    fn spawn(&'static self, allow: bool, ip: &str, port: u16) {
        let Ok(exe) = std::env::current_exe() else {
            return self
                .state
                .store(FirewallState::Unknown as u8, Ordering::Relaxed);
        };
        let ip = ip
            .parse::<std::net::IpAddr>()
            .ok()
            .filter(|a| !a.is_loopback())
            .map(|a| a.to_string())
            .unwrap_or_default();
        let started = std::thread::Builder::new()
            .name("firewall".into())
            .spawn(move || {
                let exe = exe.to_string_lossy();
                if !cfg!(windows) {
                    let now = unix_state(self, &exe, port);
                    self.state.store(now as u8, Ordering::Relaxed);
                    return;
                }
                if allow && run(&allow_script(self, &exe, port)) != Some(0) {
                    log::info!("{}: the firewall rule was not added", self.what);
                }
                let now = match run(&check_script(self, &exe, &ip, port)) {
                    Some(0) => FirewallState::Open,
                    Some(3) => FirewallState::Blocked,
                    Some(4) => FirewallState::Setting,
                    _ => FirewallState::Unknown,
                };
                let _ = self
                    .state
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |s| {
                        (allow || s != FirewallState::Asking as u8).then_some(now as u8)
                    });
            });
        if started.is_err() {
            self.state
                .store(FirewallState::Unknown as u8, Ordering::Relaxed);
        }
    }
}

fn output(program: &str, args: &[&str]) -> Option<(i32, String)> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    Some((
        out.status.code()?,
        String::from_utf8_lossy(&out.stdout).to_lowercase(),
    ))
}

pub(crate) fn mac_state(global: &str, block_all: &str, app: &str) -> FirewallState {
    if !global.contains("enabled") {
        FirewallState::Open
    } else if block_all.contains("enabled") || app.contains("is blocked") {
        FirewallState::MacBlocked
    } else {
        FirewallState::Unknown
    }
}

fn unix_state(o: &Opening, exe: &str, port: u16) -> FirewallState {
    if cfg!(target_os = "macos") {
        let fw = "/usr/libexec/ApplicationFirewall/socketfilterfw";
        let get = |arg: &[&str]| output(fw, arg).map(|(_, s)| s).unwrap_or_default();
        let global = get(&["--getglobalstate"]);
        if global.is_empty() {
            return FirewallState::Unknown;
        }
        return mac_state(
            &global,
            &get(&["--getblockall"]),
            &get(&["--getappblocked", exe]),
        );
    }
    if output("firewall-cmd", &["--state"]).is_some_and(|(code, _)| code == 0) {
        let query = format!("--query-port={port}/{}", o.protocol.to_lowercase());
        return match output("firewall-cmd", &[&query]) {
            Some((0, _)) => FirewallState::Open,
            Some((1, _)) => FirewallState::Firewalld,
            _ => FirewallState::Unknown,
        };
    }
    let ufw = std::fs::read_to_string("/etc/ufw/ufw.conf").unwrap_or_default();
    if ufw.lines().any(|l| l.trim() == "ENABLED=yes") {
        return FirewallState::Ufw;
    }
    FirewallState::Unknown
}

fn path_literal(exe: &str) -> String {
    let hex: String = exe.encode_utf16().map(|u| format!("{u:04x}")).collect();
    format!(
        "$e = -join ('{hex}' -split '(.{{4}})' | Where-Object {{ $_ }} | ForEach-Object {{ [char][Convert]::ToInt32($_, 16) }})"
    )
}

pub(crate) fn check_script(o: &Opening, exe: &str, ip: &str, port: u16) -> String {
    let proto = o.protocol;
    let remotes = if o.remote == "Any" {
        "'Any'"
    } else {
        "'Any', 'LocalSubnet', 'LocalSubnet4'"
    };
    format!(
        "{}; $port = {port}; $ip = '{ip}'; \
         function ipb($s) {{ ([Net.IPAddress]::Parse($s)).GetAddressBytes() }}; \
         function ipcmp($x, $y) {{ for ($i = 0; $i -lt $x.Length; $i++) {{ if ($x[$i] -ne $y[$i]) {{ return [int]$x[$i] - [int]$y[$i] }} }}; 0 }}; \
         function covers($list) {{ foreach ($x in @($list)) {{ $x = [string]$x; if ($x -eq 'Any') {{ return $true }}; if (-not $ip) {{ continue }}; try {{ $t = ipb $ip; \
           if ($x.Contains('/')) {{ $n, $m = $x.Split('/'); $s = ipb $n; if ($s.Length -ne $t.Length) {{ continue }}; if ($m -match '^\\d+$') {{ $k = [int]$m; $mk = @(for ($i = 0; $i -lt $t.Length; $i++) {{ (0xFF -shl (8 - [Math]::Min(8, [Math]::Max(0, $k - 8 * $i)))) -band 0xFF }}) }} else {{ $mk = ipb $m }}; \
             if ($mk.Length -eq $t.Length -and @(for ($i = 0; $i -lt $t.Length; $i++) {{ if (($t[$i] -band $mk[$i]) -ne ($s[$i] -band $mk[$i])) {{ 1 }} }}).Count -eq 0) {{ return $true }} }} \
           elseif ($x.Contains('-')) {{ $lo, $hi = $x.Split('-') | ForEach-Object {{ ,(ipb $_) }}; if ($lo.Length -eq $t.Length -and $hi.Length -eq $t.Length -and (ipcmp $t $lo) -ge 0 -and (ipcmp $t $hi) -le 0) {{ return $true }} }} \
           else {{ $s = ipb $x; if ($s.Length -eq $t.Length -and (ipcmp $t $s) -eq 0) {{ return $true }} }} }} catch {{ }} }}; $false }}; \
         $keys = @{{ Domain = 1; DomainAuthenticated = 1; Private = 2; Public = 4 }}; \
         $c = @(); if ($ip) {{ foreach ($a in @(Get-NetIPAddress -IPAddress $ip -ErrorAction SilentlyContinue)) {{ $c += @(Get-NetConnectionProfile -InterfaceIndex $a.InterfaceIndex -ErrorAction SilentlyContinue) }} }}; \
         if ($c.Count -eq 0) {{ $c = @(Get-NetConnectionProfile -ErrorAction SilentlyContinue) }}; \
         $active = 0; foreach ($x in $c) {{ $active = $active -bor $keys[[string]$x.NetworkCategory] }}; if ($active -eq 0) {{ exit 5 }}; \
         $need = 0; $on = 0; foreach ($f in @(Get-NetFirewallProfile -PolicyStore ActiveStore -ErrorAction Stop)) {{ $b = $keys[[string]$f.Name]; if (($active -band $b) -and [string]$f.Enabled -ne 'False') {{ if ([string]$f.AllowInboundRules -eq 'False' -or [string]$f.AllowLocalFirewallRules -eq 'False') {{ exit 4 }}; $on = $on -bor $b; if ([string]$f.DefaultInboundAction -ne 'Allow') {{ $need = $need -bor $b }} }} }}; if ($on -eq 0) {{ exit 0 }}; \
         $r = @(Get-NetFirewallApplicationFilter -PolicyStore ActiveStore | Where-Object {{ -not $_.Package -and ($_.Program -eq $e -or $_.Program -eq 'Any') }} | Get-NetFirewallRule -ErrorAction SilentlyContinue | Where-Object {{ [string]$_.Direction -eq 'Inbound' -and [string]$_.Enabled -eq 'True' -and -not $_.Owner }} | Where-Object {{ $p = $_ | Get-NetFirewallPortFilter; $a = $_ | Get-NetFirewallAddressFilter; [string]($_ | Get-NetFirewallServiceFilter).Service -eq 'Any' -and ([string]$p.Protocol -eq 'Any' -or [string]$p.Protocol -eq '{proto}') -and @($p.LocalPort | Where-Object {{ $_ -eq 'Any' -or $_ -eq [string]$port -or ($_ -match '^(\\d+)-(\\d+)$' -and [int]$Matches[1] -le $port -and $port -le [int]$Matches[2]) }}).Count -gt 0 -and ([string]$_.Action -eq 'Block' -or (@($a.RemoteAddress | Where-Object {{ $_ -in {remotes} }}).Count -gt 0 -and (covers $a.LocalAddress))) }} | ForEach-Object {{ $m = [int]$_.Profile; if ($m -eq 0) {{ $m = 7 }}; [pscustomobject]@{{ Name = $_.Name; Action = [string]$_.Action; Profile = $m -band $on }} }} | Where-Object {{ $_.Profile -ne 0 }}); \
         $blocks = @($r | Where-Object {{ $_.Action -eq 'Block' }}); \
         if (@($blocks | Where-Object {{ $_.Name -notlike '{proto} Query User{{*' }}).Count -gt 0) {{ exit 4 }}; if ($blocks.Count -gt 0) {{ exit 3 }}; \
         foreach ($x in $r) {{ if ($x.Action -eq 'Allow') {{ $need = $need -band -bnot $x.Profile }} }}; if ($need -eq 0) {{ exit 0 }}; exit 3",
        path_literal(exe)
    )
}

pub(crate) fn allow_script(o: &Opening, exe: &str, port: u16) -> String {
    let (proto, rule, remote) = (o.protocol, o.rule, o.remote);
    let ports = match o.ports(port) {
        (lo, hi) if lo == hi => lo.to_string(),
        (lo, hi) => format!("{lo}-{hi}"),
    };
    let elevated = format!(
        "{}; Get-NetFirewallApplicationFilter | Where-Object {{ $_.Program -eq $e }} | Get-NetFirewallRule | Where-Object {{ [string]$_.Direction -eq 'Inbound' -and (([string]$_.Action -eq 'Block' -and $_.Name -like '{proto} Query User{{*') -or $_.DisplayName -eq '{rule}') }} | Remove-NetFirewallRule -ErrorAction SilentlyContinue; \
         New-NetFirewallRule -DisplayName '{rule}' -Direction Inbound -Action Allow -Program $e -Protocol {proto} -LocalPort {ports} -RemoteAddress {remote} -Profile Any -ErrorAction Stop | Out-Null",
        path_literal(exe)
    );
    format!(
        "$b = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes('{}')); \
         $p = Start-Process (Join-Path $PSHOME 'powershell.exe') -ErrorAction Stop -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList '-NoProfile','-NonInteractive','-EncodedCommand',$b; exit $p.ExitCode",
        elevated.replace('\'', "''")
    )
}

#[cfg(windows)]
fn run(script: &str) -> Option<i32> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let root = std::env::var_os("SystemRoot")?;
    std::process::Command::new(
        std::path::Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
    )
    .args(["-NoProfile", "-NonInteractive", "-Command", script])
    .creation_flags(CREATE_NO_WINDOW)
    .status()
    .ok()
    .and_then(|s| s.code())
}

#[cfg(not(windows))]
fn run(_: &str) -> Option<i32> {
    None
}
