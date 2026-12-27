# Performance

Speed claims are worth nothing without a way to check them. This page has the numbers, how they were
measured, and the commands to repeat them on your computer.

<!-- results:start -->
<!-- results:end -->

## Method

* **Window.** Time from starting the program until a visible window at least 600 pixels wide exists, asked
  from outside every 3 ms. It is the same test for every launcher and says nothing about what is painted.
* **Ready.** Pumice also reports when its first complete frame, with your instances, has been painted.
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
