# Browser Program monitoring • design and validation backlog

**Should browser delivery run in a companion or inside OBS?** I recommend an optional native adapter with a local companion. The adapter can see the post-transition Program composite. The companion keeps codec and session failures outside OBS and allows browser transports to evolve independently of the v5 control protocol. The cost is an extra process and a raw frame transfer. An in-process plugin may save that copy but brings media negotiation and network policy into OBS.

This is a [design decision for #8067](https://github.com/obs-rust/obs-studio/issues/8067#issuecomment-8098010880). Accepting this note would not authorize capture, a network endpoint, ingest or changes to obs-websocket.

## Capability matrix

Latency describes the delivery model unless explicitly measured. Access describes the receiver, not a proposed grant to every control client.

| Interface | Video | Audio | Latency | Who can see it | Dependencies |
|---|---|---|---|---|---|
| v5 control | Scene and output state | Mute, volume and playback controls | Request or event | Authorized v5 client | obs-websocket |
| [Source screenshots](https://github.com/obsproject/obs-websocket/blob/920bef75e5f280ab8072e1b410ab75e7f4fd743d/docs/generated/protocol.md#getsourcescreenshot) | One named-source image | None | Capture, encode and polling interval | Client with screenshot access | v5, image decoder |
| [InputVolumeMeters](https://github.com/obsproject/obs-websocket/blob/920bef75e5f280ab8072e1b410ab75e7f4fd743d/docs/generated/protocol.md#inputvolumemeters) | None | Level values only | Event cadence | Subscribed v5 client | Meter subscription |
| Virtual camera and microphone status | Video activity flag | Support and activity flags | Request | Authorized control client | v5 and fork vendor support for paired audio |
| Local MCP | Single PNG of Program or source | Status only for the paired microphone | Request and PNG readback | Local OS owner or authorized loopback client | obs-mcp and attach bridge or optional HTTP |
| [NDI via DistroAV](https://github.com/DistroAV/DistroAV) | Program or Preview | Depends on routing and bus | Network and receiver dependent, unmeasured | Receivers with network and stream access | Native plugin, runtime and browser gateway |
| Companion with raw adapter | Composite Program | Selected mix | Measured RTC median age 109 ms in one 130 s run | Explicitly authorized local viewer | Adapter, local IPC and media receiver |
| In-process plugin | Could render the same composite | Could select the same mix | Potentially one less copy, unmeasured | Would need explicit media consent | Plugin, codecs and transport inside OBS |

## Existing APIs and boundaries

The [packaged local MCP API](https://github.com/obs-rust/obs-studio/blob/173f952390e3952fd994a3ad7ffa4068e7190693/docs/rust-port/mcp.md#using-mcp-with-a-packaged-obs-studio-rust-install) uses `obs-studio-rust --mcp-attach` over stdio to an owner-only Unix socket or Windows named pipe. Optional bearer-protected Streamable HTTP at `127.0.0.1:4456/mcp` is off by default. After initialization, use [tools/list and tools/call](https://github.com/obs-rust/obs-studio/blob/173f952390e3952fd994a3ad7ffa4068e7190693/rust/obs-mcp/src/server/dispatch.rs#L73-L74) to discover and invoke supported tools.

- [scene_get_current](https://github.com/obs-rust/obs-studio/blob/173f952390e3952fd994a3ad7ffa4068e7190693/rust/obs-mcp/src/tools/scenes.rs#L138-L143) returns the Program scene name. For a Program PNG, send `{"name":"screenshot","arguments":{}}` as the call parameters. The [screenshot schema](https://github.com/obs-rust/obs-studio/blob/173f952390e3952fd994a3ad7ffa4068e7190693/rust/obs-mcp/src/tools/screenshot.rs#L120-L155) also accepts `source`, `width` and `height`. This is one image per call.
- [vcam_status and vmic_status](https://github.com/obs-rust/obs-studio/blob/173f952390e3952fd994a3ad7ffa4068e7190693/rust/obs-mcp/src/tools/control.rs#L241-L260) take empty arguments. The [status fields](https://github.com/obs-rust/obs-studio/blob/173f952390e3952fd994a3ad7ffa4068e7190693/rust/obs-mcp/src/tools/control.rs#L41-L57) distinguish unsupported microphone state (null) from inactive (false). Neither tool supplies audio samples. No continuous synchronized receiver is exposed by those tools. This is a source review, not a runtime MCP measurement.
- On v5, `GetVirtualCamStatus` reports `outputActive`. For [#8066](https://github.com/obs-rust/obs-studio/issues/8066), the fork tests [CallVendorRequest](https://github.com/obs-rust/obs-studio/blob/173f952390e3952fd994a3ad7ffa4068e7190693/test/websocket-tier4/run_tier4.py#L2289-L2298) with vendor `obs-studio-rust` and [GetVirtualCamAudioStatus](https://github.com/obs-rust/obs-studio/blob/173f952390e3952fd994a3ad7ffa4068e7190693/test/websocket-tier4/run_tier4.py#L2467-L2473). Check `audioStatusSupported` before interpreting `audioActive`. Receiving virtual devices requires separate routing and permission.
- [OBS Blade](https://github.com/Kounex/obs_blade/blob/5703cb099019250aebd083db14f0e92397669127/lib/stores/views/dashboard.dart#L302-L317) demonstrates repeated screenshots and client-side transitions. During one 2.4 s Fade, six samples of the current named scene showed only endpoint colors. The native composite yielded 53 intermediate samples at the same pixel via WebRTC. This comparison does not cover MCP Program screenshots. Neither Blade nor NDI was benchmarked.

Browser WebRTC adds ICE, codec negotiation and autoplay requirements. Binary WebSocket delivery simplifies local deployment but trades bandwidth and ordered TCP stalls for that simplicity. WHIP publication requires an ingest target. It does not provide browser playback. Browser-to-OBS ingest is a separate writable-source decision. Studio Preview is a separate bus with no assumed Program audio.

## External synthetic observations

[Generate the synthetic clock, flash and tone and inspect the per-pulse and memory samples](https://github.com/RemakeLive/Next-Desk/blob/8bab6ac889586c4c61fa39d0b36f4c74177ee77c/docs/OBS-MONITOR-FIXTURE.md). The [companion measurements](https://github.com/RemakeLive/Next-Desk/blob/8bab6ac889586c4c61fa39d0b36f4c74177ee77c/docs/OBS-REMOTE.md#playback-measurements) also cover two later 90 s runs. Their numbers differ from the earlier 130 s trial below.

Stock OBS Studio 33.0.3, obs-websocket 5.7.6, software rendering, Chromium 153, Linux VM with four vCPUs and 16 GiB. These tests concern an independent local client, not code in this fork. WS below is a dedicated media channel, not the v5 control API. Neither a public endpoint nor a live output was used.

Fresh browser per arm. After a 30 s warmup, sample every 10 s for 300 s. No pixel readback or per-frame sample logging in this pass. RSS is summed across processes and may double-count shared pages. V8 used heap is separate from backing storage and native memory.

| Mode | Chromium RSS MiB, start → end → 5 s after | Renderer RSS MiB, start → end | V8 heap MiB, start → end | OBS / host / browser CPU % of one core |
| --- | --- | --- | --- | --- |
| Idle panel | 436 → 421 → 420 | 142 → 146 | 7.1 → 7.9 | 70 / 0.4 / 3 |
| WS, corrected client | 514 → 556 → 514 | 164 → 202 | 7.9 → 10.4 | 113 / 3 / 27 |
| Paced WebRTC | 719 → 710 → 718 | 366 → 392 | 7.7 → 9.0 | 110 / 8 / 18 |

The RTC run used the previous client build with identical RTC logic. A brief focused test overlapped its warmup. Peak sampled browser RSS reached 757 MiB. Neither a leak nor a permanent ceiling is established. Only Chromium and loopback were tested. The UI rate indicator is sampled, not a count of presented frames.

A separate instrumented 130 s RTC pass used a video timestamp marker and a browser audio analyser. Median frame age to canvas draw was 109 ms, p95 123 ms. Signed flash minus nearest tone onset was −49 ms during the first 30 s and −66 ms during the final 30 s, with absolute p95 of 83 and 69 ms. A negative value means video led. Sampling was at animation-frame granularity and excludes physical display/speaker latency. Payload averaged 0.436 Mbit/s. In short 14 s 640×360 30 FPS runs the binary path used 20.548 Mbit/s and WebRTC used 1.038 Mbit/s, excluding network headers. These are fixture-specific observations, not transport guarantees.

Ten RTC start/stop cycles with ten control reconnections passed. Four stopped manually, three lost the media socket and three lost control first. Each restart required another explicit action. After each settle the peer and audio context were closed, two tracks ended, the video element was paused and detached, the helper exited and only the replacement event socket remained. Leaving the page closed that socket. The native log showed ten callback attachments and ten removals.

## Observed limitations and review backlog

1. **Clock drift.** A binary receiver hit 0 displayed FPS from 210 through 310 s and stopped before the 320 s sample. A separate 300 ms timestamp advance reproduced the stop after six packets. Rebasing both tracks before the bounded picture queue evicted every due picture and skipping overlapping audio blocks kept the repeat alive through 330 s. This reproduces a failure mechanism, not the original clock source. Next, test slow and fast clocks and quantify skipped sound.
2. **Audio and latency.** A prior 130 s RTC run had zero reported RTP losses but 28,937 concealed samples out of 6,216,000. Under two CPU workers absolute skew p95 reached 105 ms. Investigate playout and overload before setting a service target. Reject any universal offset inferred from one clock.
3. **Consent and resource gates.** Default off. Require explicit owner consent per bus, separate audio permission, visible active status, one local viewer and fresh authorization on reconnect. The fixture used joint audio/video consent. Require bounded queues, stale-frame shedding, deadlines and visible failure. Budget one outstanding packet, two encoded-input pictures and five audio blocks for an initial RTC trial. Reject unpaired, stale and read-only clients before opening capture. Verify zero callbacks after loss of capability, visibility, collection or connection.
4. **Reproduction and interoperability.** Use a disposable synthetic-only profile with all devices disabled. Loop a 640×360, 30 FPS clock with a white corner flash and 660 Hz tone together for 200 ms each second at 48 kHz. Compare idle, losslessly deflated RGBA/mono PCM and paced VP8/Opus at 320×180 30 via local raw Program and mix callbacks. Do not publish an output or use external ICE. Run ten manual restarts with event-channel reconnection and a fixed three-second settle after reconnect. Log callback balance, open sockets, tracks, processes and JS heap separately. Repeat in Firefox and Safari, then investigate different displays, hardware and longer sessions. These are reproducible experimental conditions, not a turnkey benchmark.
5. **Decision gate.** Review placement, consent, codec support, CPU/memory budgets and acceptable skew first. No LAN access, Preview audio, ingest, new vendor request or core change follows automatically. Ask for a separate implementation scope only for a reproduced gap.
