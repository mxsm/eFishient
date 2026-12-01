"""Cue times in seconds from the start of each yellow-lamp thinking stage."""

from dual_revolvers import CLIP, FPS, TICKS


def cue(action, at, jitter, duration):
    return dict(action=action, at=at, jitter=jitter, duration=duration)


def choices(at, jitter, options, offset=0, once=None):
    entry = dict(at=at, jitter=jitter, offset=offset,
                 choices=[dict(action=name, duration=seconds) for name, seconds in options])
    if once:
        entry["once"] = dict(action=once[0], duration=once[1])
    return entry


MIDDLE = [("think_angle", 2.6), ("think_thread", 3.4), ("tap", 2.0)]
THINKING_CUES = {
    "intro": [
        cue("blink", 2.05, 1.45, .32),
        choices(5.0, 1.40, [("glance", 2.85), ("think_balance", 2.4), (CLIP, TICKS / FPS)]),
        cue("blink", 11.2, 1.35, .32),
    ],
    "middle": [
        choices(1.75, 1.15, MIDDLE),
        cue("blink", 8.15, 1.30, .30),
        cue("blink", 13.2, .85, .30),
        choices(16.2, 1.10, MIDDLE, offset=1),
        cue("blink", 22.8, 1.15, .32),
        cue("blink", 28.2, .70, .30),
    ],
    "long": [
        choices(1.8, 1.20, [("temple", 3.8), ("think_angle", 2.6),
                              ("think_thread", 3.4), ("stretch", 3.8),
                              ("glance", 3.15), ("think_balance", 2.4), (CLIP, TICKS / FPS)],
                once=("think_fold", 4.2)),
        cue("blink", 9.45, 1.35, .32),
        cue("blink", 15.4, 1.30, .32),
    ],
}

# Both classic players read the same complete performances. Retain the old
# timed cues for earlier runtimes and the legacy artwork exporter.
THINKING_POOL = [
    dict(action=name, duration=duration) for name, duration in (
        ("blink", .32), ("glance", 3.15), ("tap", 2.), ("temple", 3.8), ("stretch", 3.8),
        ("think_balance", 2.4), ("think_angle", 2.6), ("think_thread", 3.4),
        ("think_fold", 4.2), (CLIP, TICKS / FPS))
]
