# Performance

Speed claims are worth nothing without a way to check them. This page has the numbers, how they were
measured, and the commands to repeat them on your computer.

<!-- results:start -->

Measured on 2026-12-27: Windows 11 Pro, AMD Ryzen 7 5800X 8-Core Processor, 16 threads, 16 GB of memory.
Numbers are medians; the middle half of the runs is in brackets.

## Start-up and memory

![Time until the window is there](images/bench-window.svg)

![Memory while idle, all processes](images/bench-memory.svg)

| Launcher | Window, ms | Ready, ms | Idle memory, MB | Peak, MB | Processes | Idle CPU, % |
| --- | --- | --- | --- | --- | --- | --- |
| Prism Launcher 12.0.0 | 153 (141 to 161) | n/a | 13 (13 to 14) | 13 | 1 | 0.0 |
| Pandora Launcher 6.0.0 | 296 (292 to 298) | n/a | 30 (30 to 30) | 35 | 1 | 1.0 |
| Pumice 0.1.0 | 449 (442 to 460) | 426 (419 to 437) | 95 (94 to 96) | 100 | 7 | 0.0 |
| Modrinth App 0.25.1 | 347 (341 to 391) | n/a | 550 (519 to 654) | 593 | 23 | 1.0 |

## Installing

| What | First instance, s | Second instance, s | Check every file, s | Downloaded, MB |
| --- | --- | --- | --- | --- |
| Minecraft 1.21.1 with Fabric | 89.5 (87.1 to 98.3) | 0.22 (0.22 to 0.23) | 0.86 (0.86 to 0.87) | 880 |

## Launching

| What | From click to Java, ms | From Java to playable, s |
| --- | --- | --- |
| Minecraft 26.4.1, to the menu | 20 (19 to 21) | 9.9 (8.9 to 10.6) |
| Minecraft 26.4.1 with Fabric, into a world | 34 (32 to 37) | 12.8 (12.7 to 12.8) |

## Moving around

| Action | ms |
| --- | --- |
| Open an instance for the first time | 8.4 (8.4 to 8.4) |
| Switch to another instance | 12.4 (12.1 to 12.6) |
| Go back to a library of 60 | 12.8 (12.4 to 12.9) |

## Core operations with 200 instances

| Operation | ms |
| --- | --- |
| Open the core | 0.67 (0.66 to 0.72) |
| First list of instances | 25.24 (23.09 to 26.24) |
| List again | 0.26 (0.25 to 0.29) |
| Read one instance | 0.00 (0.00 to 0.00) |
| Read settings | 0.00 (0.00 to 0.00) |
| List the content of an instance | 0.35 (0.33 to 0.39) |

<!-- results:end -->

## Method

* **Window.** Time from starting the program until a visible window at least 600 pixels wide exists, asked
  from outside every 3 ms. It is the same test for every launcher and says nothing about what is painted.
* **Ready.** Pumice also reports when its first complete frame, with your instances, has been painted.
  Its window stays hidden until then, so this number is a little smaller than the one for the window.
  Other launchers do not tell, so there is no comparison for it.
* **Idle memory.** The private working set (Windows) or proportional share (Linux) of the program *and all its
  child processes*, 15 seconds after the window appeared. Web views and Electron keep most of their memory in
  children, so counting only the main process would flatter them, and us.
* **Advertising counts too.** Signed out and without a subscription, the Modrinth App shows ads in a web view of
  its own. In our runs that alone started up to 18 more processes, and the number changed from run to run. Its memory
  without ads is lower than the table says.
* One start is thrown away, so that the disk cache is warm for everybody. Launchers with an account
  system were measured signed out.
* **Installing** includes the download, so it depends on your connection. The second instance shows what
  sharing files saves.
* **Launching** goes from the call that the Play button makes to the moment when the game reports its
  menu or its world in the log.

The computer was not idle: a game editor with a project was open and other work went on now and then. That
hits every launcher alike, but expect better numbers on a quiet computer. The middle half of the runs says how much
they varied.

What these numbers cannot tell: how a launcher feels after hours of use, how it behaves on slow disks, or
how fast your modpack is. The last one you can measure yourself in an instance, under Performance.

## Repeat it

```sh
cargo build --release -p pumice-bench
pumice-bench app --name Pumice --exe path/to/Pumice > bench/results/pumice.json
pumice-bench app --name "Other launcher" --exe path/to/other > bench/results/other.json
pumice-bench install --version 1.21.1 --loader fabric > bench/results/install.json
pumice-bench launch --home path/to/data --instance my-instance --world "My World" > bench/results/launch.json
pumice-bench core > bench/results/core.json
node scripts/bench-ui.mjs path/to/Pumice > bench/results/ui.json
node scripts/bench-report.mjs bench/results
```

Results from other computers are welcome: open a pull request that adds a folder under `bench/results`.
