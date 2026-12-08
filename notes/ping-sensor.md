# Ping sensor — resume notes (2026-12-08)

Lives on the fork's `main` only; never put it on the `ping-sensor` branch that goes upstream.

Fork `main`: 4 pushed commits — `48dec16` probe, `7ca8e6e` interface selection, `5e910a6` .gitignore
(keep out of the PR), `4e07610` jitter sign removed. Panel runs a local Flatpak build (verified).
Tests: 39 pass; the `level_bar` failure and the broken `--all-features` build are pre-existing.
Upstream: `cosmic-ext-orbit/cosmic-ext-applet-minimon`, main at `b020362` (our base, no rebase).
`gh` is logged in as `apnea`.

## Open
1. IPv6 testing: (a) router's own IPv6 [preferred], (b) loopback `::1` only, (c) HE tunnel [invasive].
2. IPv6 in the same PR? (lean: yes, tested ourselves first).
3. PR text below: proposed, not yet signed off.
4. Optional one-line `justfile` fix (cargo-sources output path). Yes/no?

## IPv6
- Probe is IPv4-only; on dual-stack networks it measures the non-preferred path.
- ICMPv6 over `::1` works unprivileged here. This machine has no global IPv6.
- Change: `AF_INET6`/`IPPROTO_ICMPV6` socket; `resolve()` takes the first address of either family;
  interface/route lookups follow that family; tests on `::1`.

## Opening the PR
Branch `ping-sensor` from `b020362`, cherry-pick `48dec16 7ca8e6e 4e07610` (+ IPv6 commit), push, then
`gh pr create --repo cosmic-ext-orbit/cosmic-ext-applet-minimon --base main --head apnea:ping-sensor`.

## Proposed PR text (awaiting sign-off)
Title: **Add Ping sensor with latency and jitter**

> Adds a **Ping** sensor: the round-trip time to a host and the jitter of the recent replies, shown as two values and a two-line chart like the Network probe.
>
> The network sensor reads throughput from the interface counters in sysfs, so it can show traffic but cannot tell whether the link actually works. This sensor covers that other half: how long a round trip takes and how stable it is.
>
> - One echo request per second to a configurable host (`google.com` by default), through `Automatic` (the default route, as `ping` in a shell would) or a chosen interface; the settings page shows the interface in use.
> - Line 1 is the round-trip time of the newest request, line 2 the standard deviation of the newest replies (the "Jitter window", 5–120, default 20), the measure `ping` reports as `mdev`.
> - Line and vertical-bar charts, with configurable chart and value colors like the other sensors.
> - Off by default, like System Load. Configs saved before the sensor existed keep loading, and it is appended to the content order.
>
> ## Why the Flatpak gains `--share=network`
> Every existing sensor reads state from files: CPU, memory and disk from `/proc` and `/sys`, network throughput from the byte counters in `/sys/class/net`. None of them talk to the network, so none needed access to it. This sensor is the first to read the **state** of the network rather than its counters: whether the link works, how long a round trip takes, how stable it is. That requires sending and receiving packets in the host's network namespace. The "Interface in use" row relies on the same access, since it consults the routing table.
>
> What the access is used for is small: one ICMP socket, no listening service, one request per second, and only while the sensor is enabled. The sensor is off by default, so there is no traffic until a user turns it on.
>
> The change is one line in the manifest and easy to reverse. A user who does not want it can revoke the permission for this app (for example with Flatseal), and the sensor keeps working by running the system `ping` on the host.
>
> It also lets later sensors read other network state, such as Wi-Fi signal quality, gateway latency or DNS lookup time, without further permission changes.
>
> ## How it works
> - Probing runs on a background thread, started only while the sensor is visible or its settings page is open; the UI never blocks on DNS or a timeout.
> - Echo requests use an unprivileged ICMP socket (`SOCK_DGRAM`/`IPPROTO_ICMP`). Where the system does not allow one, it falls back to the system `ping` (`flatpak-spawn --host` inside Flatpak).
> - A chosen interface is honoured by binding to its IPv4 address (`ping -I` in the fallback); it needs an IPv4 address and a route to the host.
> - The chart is `double_line_ms` in `src/svg_graph.rs`, sharing its body with `double_line`; a test locks the existing output.
> - IPv4 only: on a dual-stack network the probe takes the IPv4 path even where the system prefers IPv6. IPv6 would need an `AF_INET6`/`IPPROTO_ICMPV6` socket and to use whichever address the resolver returns first.  ← changes if IPv6 lands
>
> Validation:
> - 39 tests pass with `cargo test`, plus four under `cargo test -- --ignored` that do real probes: loopback ICMP, the real `ping`, and a round trip to google.com.
> - Tested locally in COSMIC, as a debug build and as a Flatpak build in the panel.
> - Not from this change: `cargo clippy --all-features` does not compile in `src/charts/` on `main`, and `level_bar_stays_inside_the_frame_at_its_ends` fails on `main` as well.

## Working notes
- Rebuild: `just flatpak-builder` — ~6 min the first time (downloads the SDK), ~2 min after.
  If /tmp was wiped, first: `python3 -m venv /tmp/opencode/venv && /tmp/opencode/venv/bin/pip install toml aiohttp`.
- After a rebuild: `kill <applet pid>` respawns the applet; confirm with `sha256sum /proc/<pid>/exe`
  against the installed binary.
- Rollback: `flatpak update --user --commit=73bdc0e3be2b1838c824eeab3d306e0b5cce7f8dbe974a1a2eb2352a6050609f io.github.cosmic_utils.minimon-applet`.
- For the assistant: no crate-wide `cargo fmt`; no sudo/firewall/network commands without asking;
  shell tools may print UTC while journal and git print CET.
