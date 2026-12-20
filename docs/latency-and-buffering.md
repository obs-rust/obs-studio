# What affects latency and buffering?

Latency is the time from something happening in front of your camera or mic
to the viewer seeing or hearing it. OBS has to capture, encode and send the
stream. The service may re-encode it, and the viewer's player buffers video
before showing it. The same OBS settings can feel different on different
services and connections.

## In the Auto-Configuration Wizard

Choosing **I'll stream**, **I'll record**, or virtual camera decides which
pages and tests you see. Those choices do not change latency. If you're
streaming, the Video Settings page also offers a separate **Latency** choice.

- **Standard (recommended)** keeps your current latency settings.
- **Low latency (interactive streams)** can lower video quality at the same
  bitrate and cause audio dropouts on a busy system. Review the settings on
  the results page before saving. With an Advanced Output profile, these
  changes apply only if you also choose to switch to Simple Output.

Low latency makes these changes:

| Setting | Effect |
| --- | --- |
| `SimpleOutput/StreamLowLatency` on | In Simple Output, x264 uses its `zerolatency` tune, which disables B-frames and look-ahead. Native NVENC H.264 uses zero B-frames and turns look-ahead off. Other encoders and service-managed Enhanced Broadcasting keep their own encoder settings. A recording that shares the stream encoder shares its tuning. You can turn this setting off in **Settings → Output → Simple → Streaming**. |
| `Output/DelayEnable` off | Turns off the deliberate stream delay in this profile. Re-enable it under **Settings → Advanced → Stream Delay**. |
| `Audio/LowLatencyAudioBuffering` on | Uses a smaller, fixed audio buffer for all profiles after restarting OBS. You can turn this off in **Settings → Audio → Advanced**. |

The wizard leaves presets, the service's keyframe interval and network settings
out of the Low latency choice.

## Settings that affect latency

| Setting | What it changes |
| --- | --- |
| Keyframe interval | A keyframe is a complete picture that a player can start decoding from. Shorter intervals can help viewers join sooner or let the service make shorter segments, at a cost in compression efficiency. Use the interval required by your service. |
| B-frames and look-ahead | B-frames use past and future frames to compress video. Look-ahead lets the encoder plan how to spend bits over upcoming frames. Both can improve quality at a given bitrate and can make the encoder wait for more frames. |
| x264 `zerolatency` and encoder presets | The x264 tune removes several encoder queues. Presets trade encoding speed for compression efficiency. A slower preset can improve quality, but can fall behind if your machine cannot keep up. In Advanced Output, options depend on the encoder. |
| Stream delay | Adds a deliberate wait before sending. The duration controls how long OBS holds the stream, and the preserve setting controls whether OBS tries to keep queued content on reconnect. |
| Network optimizations and TCP pacing | In **Settings → Advanced → Network**, where the streaming protocol offers them, these affect how OBS sends data. Pacing spreads sends out to reduce bursts. The effect depends on the route to the ingest server. |
| Dynamic bitrate | When enabled for a supported output, OBS can lower the bitrate during congestion to keep sending without building a larger queue or dropping as many frames. Picture quality may drop while the connection is congested. |
| Low-latency audio buffering | Gives delayed audio less time to catch up. A busy system or a source that delivers audio late may glitch or drop audio. |
| OBS pipeline | The project has reduced internal delays automatically, including GPU encoding waits and output or mux buffering. These improvements have no setting to turn on. [GPU encoding work](https://github.com/obs-rust/obs-studio/issues/6559) · [Output buffering work](https://github.com/obs-rust/obs-studio/issues/6574) |

When checking a change, compare what happens on camera or in the mix with
what a viewer actually sees and hears. Keep the same service, player settings
and connection for both runs.
