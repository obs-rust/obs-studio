# Browser Program monitoring • design and validation backlog

Refs [#8067](https://github.com/obs-rust/obs-studio/issues/8067#issuecomment-8098010880). Design review only. Should the first experiment keep delivery in a companion with an optional native adapter? No endpoint, wire format, implementation approval or change to obs-websocket is proposed here.

## Existing options

- [GetSourceScreenshot](https://github.com/obsproject/obs-websocket/blob/920bef75e5f280ab8072e1b410ab75e7f4fd743d/docs/generated/protocol.md#getsourcescreenshot) can follow named scenes. [OBS Blade](https://github.com/Kounex/obs_blade/blob/master/lib/stores/views/dashboard.dart#L302-L317) demonstrates polling. This is useful visual monitoring today. In one 2.4 s Fade, six samples of the current Program scene showed only endpoint colors. The native composite yielded 53 intermediate samples at the same pixel via WebRTC. This concerns named-scene polling, not every possible screenshot target.
- [InputVolumeMeters](https://github.com/obsproject/obs-websocket/blob/920bef75e5f280ab8072e1b410ab75e7f4fd743d/docs/generated/protocol.md#inputvolumemeters) gives levels. GetVirtualCamStatus and [#8066](https://github.com/obs-rust/obs-studio/issues/8066) describe output state and fallback. They do not carry audio samples. Virtual devices require separate routing and permission.
- [NDI via DistroAV](https://github.com/DistroAV/DistroAV) is an independent option on managed studio networks. Browser use needs a bridge and separate discovery, licensing and access review. Neither Blade nor NDI was benchmarked.
- Keep authenticated v5 control, state events and manual stills. A local companion isolates encoder and session faults from OBS. A native adapter supplies post-transition Program and an explicitly selected mix. In-process delivery saves a copy but moves codecs, network policy and failure handling inside OBS. A standalone companion can use existing stills without native capture.
- Browser WebRTC offers coded tracks and jitter buffering but adds ICE, codec negotiation and autoplay requirements. Binary WebSocket delivery simplifies a local deployment but trades bandwidth and ordered TCP stalls for that simplicity. WHIP publication needs an ingest target and is not a browser playback endpoint. Browser-to-OBS ingest is a separate writable-source decision. Studio Preview is a separate bus with no assumed Program audio.

## External synthetic observations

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
4. **Reproduction and interoperability.** Use a disposable synthetic-only profile with all devices disabled. Loop a 640×360, 30 FPS clock with a white corner flash and 660 Hz tone together for 200 ms each second at 48 kHz. Compare idle, losslessly deflated RGBA/mono PCM and paced VP8/Opus at 320×180 30 via local raw Program and mix callbacks. Do not publish an output or use external ICE. Run ten manual restarts with event-channel reconnection and a fixed three-second settle after reconnect. Log callback balance, open sockets, tracks, processes and JS heap separately. Repeat in Firefox and Safari, then investigate different displays, hardware and longer sessions. These are reproducible experimental conditions, not a public turnkey client.
5. **Decision gate.** Review placement, consent, codec support, CPU/memory budgets and acceptable skew first. No LAN access, Preview audio, ingest, new vendor request or core change follows automatically. Ask for a separate implementation scope only for a reproduced gap.
