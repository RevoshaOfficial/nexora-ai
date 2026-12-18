# Performance evidence

## Intel baseline · 18 December 2026

On an Intel Core i7 with 16 GB RAM and macOS 26.7.3, the repository's Python 3.12.16 replay ran nine audio fixtures ten times each. The development interpreter used existing local runtime dependencies for missing imports. Run from a provisioned checkout with the local speech dependencies available.

```sh
.venv/bin/python scripts/bench_speed.py --replay --runs 10 --label intel
```

The metric is the time on the audio timeline from the final voiced 20 ms interval to endpoint detection. Replaying identical samples measures the decision rule. It cannot measure speech onset, wall-clock inference speed or the time to hear a response.

| Input | p50 | p95 | Early cuts | No end within 3 s |
| --- | ---: | ---: | ---: | ---: |
| answer, pause, search | 520 ms each | 520 ms each | 0/30 | 0/30 |
| click, find, scroll, trailing | 540 ms each | 540 ms each | 0/40 | 0/40 |
| scroll with fan | 820 ms | 820 ms | 0/10 | 0/10 |
| scroll with cough | 1780 ms | 1780 ms | 0/10 | 0/10 |

Cough noise delayed endpointing by 1240 ms relative to the clean scroll fixture. Before shortening silence windows, test natural pauses and overlapping speech for false interruptions. The initial end-to-end search benchmark was blocked at local socket binding. A later probe could use TCP but still could not bind the Unix control socket.

## Measurement plan

| Interaction | Start and finish | Target |
| --- | --- | ---: |
| Floating interface | Shortcut event to first usable frame, warm | <200 ms |
| Voice detection | First voiced sample to listening indicator | <100 ms |
| Screen capture | Request to usable, masked frame | <100 ms |
| Local action | Dispatch to verified fixture state, separate mouse and keyboard | <100 ms |
| Interruption | Speech onset or stop to playback silence | <200 ms |
| Provider | Request ready to first useful response on a suitable connection | <1 s |

All are objectives. For each revision record OS, chip, power mode, model, network, frame dimensions and mode. Separate cold launch and warm runs. Use monotonic timestamps, repeated inputs, p50 and p95, sample counts, errors and drop rates. Track audio conversion, visual processing, bytes transferred, voice-to-first-audio and complete task time separately. Compare idle, listening and active CPU, resident memory, network and energy over equal intervals with a fixed workload. Never record personal content. No live parity claim is supported.
