# Shared host observation

Observed 2026-10-09 17:43:06 Europe/Athens during the last slow-cache representative run.
This is an active shared host, not a quiet-host benchmark. No unrelated process was changed.
Every JSON result also records the process list before its fixture, before/after load, and
100 ms load/counter samples. No controlled CPU-contention experiment was run.

Exact commands:

```sh
ps -Ao pid,pcpu,comm -r | head -15
/usr/bin/top -l 1 -n 0 | head -12
```

Raw observed output:

```text
  PID  %CPU COMM
11199 108.3 node
  457  94.4 /usr/libexec/dasd
90047  82.2 /System/Library/Frameworks/CoreSpotlight.framework/spotlightknowledged
  481  44.6 /System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer
 7670  24.4 node
  492  24.1 /System/Library/PrivateFrameworks/CoreAnalytics.framework/Support/analyticsd
    1  19.7 /sbin/launchd
 1017  13.7 pi
 1058  12.4 /Applications/iTerm.app/Contents/MacOS/iTerm2
  852  10.2 /System/Library/PrivateFrameworks/IMCore.framework/imagent.app/Contents/MacOS/imagent
  472   8.7 /usr/sbin/notifyd
  444   5.9 /System/Library/PrivateFrameworks/CoreDuetContext.framework/Resources/contextstored
51979   3.5 /usr/libexec/PerfPowerServices
23348   3.0 /Library/PrivilegedHelperTools/to.nostrvpn.nvpn
Processes: 1070 total, 10 running, 1060 sleeping, 8157 threads
2026/10/09 17:43:06
Load Avg: 6.99, 7.56, 7.21
CPU usage: 29.86% user, 16.72% sys, 53.40% idle
SharedLibs: 916M resident, 134M data, 330M linkedit.
MemRegions: 638318 total, 11G resident, 257M private, 2559M shared.
PhysMem: 34G used (6543M wired, 10G compressor), 900M unused.
VM: 1045T vsize, 6144M framework vsize, 20367309(0) swapins, 23942247(0) swapouts.
Networks: packets: 618429109/637G in, 247583836/78G out.
Disks: 3463789623/49T read, 768045564/25T written.
```
