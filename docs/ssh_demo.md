# demo.hotpath.rs setup

AWS `t4g.micro` (aarch64, 2 vCPU, 1 GB, Ubuntu 24.04), tailnet name `ssh-demo` with tag `tag:demo`.

- **Port 22**: [`tuihost`](https://github.com/pawurb/tuihost-rs) - public demo, any username, runs the hotpath console TUI
- **Port 2222**: `sshd-admin` - admin, key-only, reachable only over Tailscale

Only TCP 22 is open in the AWS security group. One session costs ~40 MB RSS and ~8% of a vCPU; the OS baseline is ~270 MB.

## tuihost

`/etc/systemd/system/tuihost.service`:
```ini
[Unit]
Description=TUI SSH Host for Hotpath Console
After=network.target

[Service]
Type=simple
User=tuihost
Group=tuihost
ExecStart=/usr/local/bin/tuihost -l 0.0.0.0:22 -k /etc/tuihost/host_key --max-connections 12 --timeout 600 --max-session-duration 600 -e HOTPATH_EXCLUDE_WRAPPER=true -e HOTPATH_FUNCTIONS_LIMIT=15 -c /usr/local/bin/hotpath-wrapper.sh
Environment=NO_COLOR=1
Restart=always
RestartSec=5

# ~40M per session x 12 sessions
MemoryHigh=480M
MemoryMax=520M
MemorySwapMax=0
OOMPolicy=continue
CPUQuota=150%
TasksMax=2048
LimitNOFILE=65536

NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectControlGroups=yes
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectClock=yes
ProtectHostname=yes
ProtectProc=invisible
ProcSubset=pid
LockPersonality=yes
MemoryDenyWriteExecute=yes
RemoveIPC=yes
UMask=0077
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM

AmbientCapabilities=CAP_NET_BIND_SERVICE
CapabilityBoundingSet=CAP_NET_BIND_SERVICE

[Install]
WantedBy=multi-user.target
```

`/usr/local/bin/hotpath-wrapper.sh`:
```bash
#!/bin/bash
PORT=$((RANDOM % 16384 + 49152))
export HOTPATH_METRICS_PORT="$PORT"
export HOTPATH_DISABLE_SAMPLY_LOAD=1
export HOTPATH_DISABLE_HINTS=1
export HOTPATH_DISABLE_TUI_HINTS=1
exec /usr/local/bin/hotpath console --metrics-port "$PORT"
```

Service user and host key (keep the same key across servers):
```bash
useradd --system --no-create-home --shell /usr/sbin/nologin tuihost
install -d -m 700 -o tuihost -g tuihost /etc/tuihost
# /etc/tuihost/host_key: Ed25519, tuihost:tuihost, mode 600
```

## sshd-admin

`/etc/systemd/system/sshd-admin.service`:
```ini
[Unit]
Description=OpenSSH Admin Server (Port 2222)
After=network.target auditd.service
ConditionPathExists=!/etc/ssh/sshd_not_to_be_run

[Service]
EnvironmentFile=-/etc/default/ssh
ExecStartPre=/usr/sbin/sshd -t -f /etc/ssh/sshd_config_admin
ExecStart=/usr/sbin/sshd -D -f /etc/ssh/sshd_config_admin
ExecReload=/bin/kill -HUP $MAINPID
KillMode=process
Restart=on-failure
RestartPreventExitStatus=255
Type=notify
RuntimeDirectory=sshd-admin
RuntimeDirectoryMode=0755

[Install]
WantedBy=multi-user.target
```

`/etc/ssh/sshd_config_admin`:
```
Port 2222
HostKey /etc/ssh/ssh_host_ed25519_key
PermitRootLogin prohibit-password
AllowUsers root
AuthenticationMethods publickey
PubkeyAuthentication yes
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitEmptyPasswords no
UsePAM yes
MaxAuthTries 3
LoginGraceTime 30
MaxStartups 10:30:60
MaxSessions 4
ClientAliveInterval 300
ClientAliveCountMax 2
X11Forwarding no
AllowAgentForwarding no
AllowTcpForwarding no
AllowStreamLocalForwarding no
PermitTunnel no
GatewayPorts no
PermitUserEnvironment no
UseDNS no
PrintMotd no
LogLevel VERBOSE
AcceptEnv LANG LC_*
Subsystem sftp /usr/lib/openssh/sftp-server

KexAlgorithms sntrup761x25519-sha512@openssh.com,curve25519-sha256,curve25519-sha256@libssh.org
Ciphers chacha20-poly1305@openssh.com,aes256-gcm@openssh.com,aes128-gcm@openssh.com
MACs hmac-sha2-512-etm@openssh.com,hmac-sha2-256-etm@openssh.com,umac-128-etm@openssh.com
HostKeyAlgorithms ssh-ed25519
PubkeyAcceptedAlgorithms ssh-ed25519,sk-ssh-ed25519@openssh.com,rsa-sha2-512,rsa-sha2-256
```

`/etc/tmpfiles.d/sshd.conf`:
```
d /run/sshd 0755 root root -
```

Stock OpenSSH (`ssh.socket` and `ssh.service`) is masked.

## Tailscale

```bash
curl -fsSL https://tailscale.com/install.sh | sh
tailscale up --hostname=ssh-demo
```

Then add `tag:demo` in the admin console (Machines - Edit ACL tags); untagged nodes are blocked by the tailnet policy.

```bash
ssh -p 2222 root@ssh-demo.<tailnet>.ts.net
```

Break-glass: Session Manager (instance role with `AmazonSSMManagedInstanceCore`) or a reboot.

## Hardening

`/etc/sysctl.d/60-hardening.conf`:
```
net.ipv4.conf.all.accept_redirects = 0
net.ipv4.conf.default.accept_redirects = 0
net.ipv4.conf.all.secure_redirects = 0
net.ipv4.conf.default.secure_redirects = 0
net.ipv4.conf.all.send_redirects = 0
net.ipv4.conf.default.send_redirects = 0
net.ipv6.conf.all.accept_redirects = 0
net.ipv6.conf.default.accept_redirects = 0
net.ipv4.conf.all.log_martians = 1
net.ipv4.conf.default.log_martians = 1
net.ipv4.icmp_echo_ignore_broadcasts = 1
kernel.kptr_restrict = 2
kernel.sysrq = 0
fs.protected_fifos = 2
fs.protected_regular = 2
fs.suid_dumpable = 0
```

`/etc/apt/apt.conf.d/52unattended-reboot`:
```
Unattended-Upgrade::Automatic-Reboot "true";
Unattended-Upgrade::Automatic-Reboot-WithUsers "true";
Unattended-Upgrade::Automatic-Reboot-Time "04:00";
Unattended-Upgrade::Remove-Unused-Dependencies "true";
Unattended-Upgrade::Remove-Unused-Kernel-Packages "true";
```

`/etc/systemd/journald.conf.d/size.conf`:
```
[Journal]
SystemMaxUse=200M
```

Disabled: `ModemManager`, `open-vm-tools`, `vgauth`, `udisks2`, `open-iscsi`, `iscsid.socket`, `apport`.

## First-time setup

1. Tailscale, root `authorized_keys`, sshd-admin; verify login over Tailscale.
2. tuihost user, host key, deploy (below).
3. Swap port 22:
   ```bash
   systemctl disable --now ssh.socket ssh.service
   systemctl mask ssh.socket ssh.service
   systemd-tmpfiles --create /etc/tmpfiles.d/sshd.conf  # stopping ssh.service deletes /run/sshd
   systemctl enable --now tuihost
   ```
4. Hardening, `apt full-upgrade`, reboot.

## Build and deploy

```bash
TARGET=aarch64-unknown-linux-gnu

# hotpath-rs
RUSTFLAGS="--cfg tokio_unstable" cross build --release --target $TARGET \
  -p hotpath --bin hotpath --features='tui,hotpath-alloc,demo'
# tuihost-rs
cross build --release --target $TARGET

HOST=ssh-demo.<tailnet>.ts.net
scp -P 2222 hotpath tuihost hotpath-wrapper.sh tuihost.service root@$HOST:/tmp/
ssh -p 2222 root@$HOST '
  set -e
  cd /tmp
  install -m 755 hotpath tuihost hotpath-wrapper.sh /usr/local/bin/
  install -m 644 tuihost.service /etc/systemd/system/
  rm hotpath tuihost hotpath-wrapper.sh tuihost.service
  systemctl daemon-reload
  systemctl restart tuihost
'
```

## Troubleshooting

- `tuihost` fails to bind: `ss -tlnp | grep :22` (usually `ssh.socket` not masked).
- 2222 "Connection reset by peer": `/run/sshd` missing, run `systemd-tmpfiles --create /etc/tmpfiles.d/sshd.conf` or reboot.
- 2222 timeout: machine offline in the tailnet or missing `tag:demo`.

## Rollback

```bash
systemctl disable --now tuihost
systemctl unmask ssh.socket ssh
systemctl enable --now ssh.socket
```
