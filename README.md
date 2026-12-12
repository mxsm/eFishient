# eFishient

![Three eFishient characters thinking, running a tool, and raising a hand for approval](assets/design/efishient-cover.png)

English · [简体中文](README.zh-CN.md)

eFishient is a Windows desktop pet written in Rust. Each Codex session or subagent you select gets its own character. A yellow light means it is thinking. When a local tool runs, it hammers iron, pumps the bellows or shovels ore into the furnace. It sends radio signals during network calls and raises a hand with its red light on when it needs your input. When several agents are working at once, you can see which one needs you at a glance.

## Rust desktop app for Windows x64

Extract the portable package and double-click `eFishient.exe`. Click the eFishient icon in the system tray and select the Codex sessions you want to follow. By default, all selected sessions appear. Open **最多显示的会话数** in the same menu to set a maximum or enter **0** for unlimited. When space is limited, sessions that need your input appear first, followed by working sessions.

### Ask Codex to build and start eFishient

Open this repository in Codex on Windows and paste one of the prompts below. The `$efishient-desktop` skill covers the Rust desktop app and its local receiver. For an AI coding agent that opens instructions by file path, ask it to read [.agents/skills/efishient-desktop/SKILL.md](.agents/skills/efishient-desktop/SKILL.md) first.

**Build and run the current checkout**

```text
Use $efishient-desktop to compile this checkout and start the Rust desktop app in live mode. Reuse the local receiver if it is already running. Verify the tray icon and report the receiver port and how many Codex sessions it sees.
```

**Start an existing portable installation**

```text
Use $efishient-desktop to start my installed copy of eFishient in live mode. Check which processes are already running, start any missing ones, and verify the receiver responds.
```

If your portable installation is outside the checkout, include its folder path in the prompt. The [source commands](#run-from-source) below also work from PowerShell.

## Codex hooks and eFishient actions

The Rust desktop app listens for 10 Codex hooks by default. The receiver tracks active tools, questions, and approval requests for each session. Events from a subagent belong to its own character, identified by `agent_id`. The table describes the default animation pack. [Browse the action gallery](#efishient-action-gallery).

| Codex hook | Trigger and receiver event | What the character does |
| --- | --- | --- |
| `UserPromptSubmit`, `SubagentStart` | A user submits a prompt or a subagent starts → `begin` | A fresh turn with no tool running starts with a yellow thinking light. While it thinks, the character plays ten gestures in shuffled order, including a chin-rest blink and a twin-revolver twirl. |
| `PreModelRequest` | A model request is about to start → `waiting`. Background context compaction is filtered out. | The light stays yellow while waiting for the model. If a tool is still running or an approval is pending, the character continues the corresponding action. |
| `PreToolUse` | A regular tool call starts → `tool_start` | Local commands and file edits such as `exec_command` and `apply_patch` make the character hammer iron, pump the bellows or shovel ore. The character keeps the same action while the local tool runs. Web searches and fetches such as `web.run` bring out the radio. If the tool category is unknown, the character walks or rides with its green light on. |
| `PreToolUse`, `PostToolUse` | A passive wait such as `wait_agent`, `wait_threads`, or `sleep` starts or finishes → `waiting` | When waiting is the only activity, the character thinks with its yellow light on. |
| `PreToolUse`, `PermissionRequest` | `request_user_input` or `request_user_input_async` asks a question, or a tool requests permission → `attention` | The red light comes on and the character raises a hand. During hammering it can keep working with its free hand. If both hands are busy with the bellows or shovel, it raises a hand and resumes the action after you respond if the tool is still running. |
| `PostToolUse` | A tool or question returns → `tool_end` | On Codex Desktop, delivery of an asynchronous question leaves the hand raised until the user answers the outstanding cards. Any remaining tool or question determines the next action. When returning to thinking, the character finishes the current cycle. The hammer and radio have closing gestures. The bellows and shovel fade out. |
| `Stop`, `Interrupt`, `SubagentStop` | A turn finishes, is interrupted, or a subagent stops → `end` | Walklight sits down. A check lights up in its green lens, its yellow lens smiles, and its red lens counts the seconds left in the 60-second wait. At zero it blooms once and disappears. New activity cancels the countdown. |
| `SessionEnd` | The session disconnects → `detach` | The receiver drops its hook state for that session. A seated character keeps its existing departure timer. |

**When a question arrives during a test run.** If a terminal is running tests with the hammering action and the same session asks a question, the character raises one hand and keeps hammering with the other. Answer first and it lowers its hand while the tests continue. If the tests finish first, it puts down the hammer and keeps its hand up. If the command itself is waiting for permission to start and no other local tool is running, the character simply raises its hand.

The receiver also checks activity from the same turn to identify tools such as Codex-hosted web search. If the receiver disconnects, active characters switch off their lights and rest. When Codex confirms that a session has been permanently deleted, its character blooms from its current pose and disappears. [Hook event mapping](rust/src/hook_event.rs) · [Receiver state logic](python/efishient.py) · [eFishient animation manifest](assets/packs/walklight/pack.json)

### eFishient action gallery

These clips show the default animation pack in action. To try one on your desktop, right-click a character and open the animation preview submenu.

| General work · Walking | Waiting for the model · Looking up | Waiting for input · Hand raised |
| :---: | :---: | :---: |
| ![The green light is on as eFishient walks forward](assets/design/walklight-actions/working.gif) | ![With its yellow light on, eFishient rests its chin in its hand and looks up](assets/design/walklight-actions/glance.png) | ![With its red light on, eFishient raises an open hand](assets/design/walklight-actions/attention.png) |

| Local tool · Hammer and sparks ([storyboard](assets/design/efishient-solo-forge-impact.png) · [spark detail](assets/design/efishient-solo-forge-sparks.png)) | Network tool · Signal and echo | Waiting for input while a local tool runs |
| :---: | :---: | :---: |
| ![eFishient strikes the hot iron. Sparks fan upward and to both sides, and embers fall past the anvil as the hammer rebounds.](assets/design/walklight-actions/local_tool.gif) | ![eFishient sends a radio signal and waits for the echo](assets/design/walklight-actions/network_tool.gif) | <img src="assets/design/walklight-forge-and-attention.gif" width="180" alt="eFishient holds one hand up while the other draws the hammer back and strikes the anvil"> |

**Local tool · Hand bellows.** The charcoal brightens as the piston gains speed. Flames rise from gaps between the coals, and the stronger push lifts a spray of sparks over the rim. At each reversal the flames settle back into the bed. [60 fps video](assets/design/walklight-actions/bellows_tool.mp4) · [Full HD still](assets/design/walklight-actions/bellows_tool.png)

![Walklight pumps a wooden bellows as the charcoal and flame brighten](assets/design/walklight-actions/bellows_tool.gif)

**Local tool · 一铲鱼火 (Ore shovel).** Walklight feeds the furnace a scoop of ore. A fiery koi leaps from the chimney and drops a golden scale into the empty shovel. [60 fps video](assets/design/walklight-actions/ore-shovel.mp4) · [Storyboard](assets/design/walklight-ore-shovel.md)

![Walklight shovels ore into the furnace and catches a golden scale](assets/design/walklight-actions/ore_shovel_tool.gif)

Right-click the character and open **本地工具动作** to select the hammer, bellows or shovel. Choose **每次随机** to shuffle all three.

| Turn ended · Sitting down | Receiver disconnected · Lights out | Stopped for 60 seconds · Bloom |
| :---: | :---: | :---: |
| ![Walklight settles onto its boots, lights a green check and counts down in its red lens](assets/design/walklight-actions/stopped.gif) | ![With all three lights out, eFishient bows its head to rest](assets/design/walklight-actions/offline.png) | ![The seated character blossoms into flowers and the petals fade away](assets/design/walklight-actions/delete_stopped.gif) |

The sitting preview skips the middle of the minute. On the desktop, the red light counts down in real time for each session. [View the seated pose](assets/design/walklight-actions/stopped.png)

<details>
<summary>Four walks, a Tomahawk ride, and their turns</summary>

The Rust desktop pet matches each walk to the distance it travels. Watch the planted boot as the other leg swings past and the lamp shifts its weight. [Walk-cycle design and key poses](assets/design/walklight-natural-stride.md)

| Gait | Walking | Slowing to turn |
| :---: | :---: | :---: |
| Natural stride | ![Walking at an easy pace](assets/design/walklight-actions/working.gif) | ![The natural stride slows at the turning point](assets/design/walklight-actions/turn_working.gif) |
| Patrol | ![Patrolling with hands behind the back](assets/design/walklight-actions/walk_patrol.gif) | ![The patrol slows at the turning point](assets/design/walklight-actions/turn_walk_patrol.gif) |
| Brisk walk | ![Taking brisk steps with swinging arms](assets/design/walklight-actions/walk_brisk.gif) | ![The brisk walk slows at the turning point](assets/design/walklight-actions/turn_walk_brisk.gif) |
| Scouting step | ![Lifting a boot to test the next step](assets/design/walklight-actions/walk_scout.gif) | ![The scouting step slows at the turning point](assets/design/walklight-actions/turn_walk_scout.gif) |

During uninterrupted work, Walklight switches between four walking gaits and a cartoon Dodge Tomahawk ride at varied intervals. The bike cruises along level stretches, crosses the desktop diagonally, climbs gentle slopes, and banks at the edge of the work area. Right-click Walklight and choose **预览动作 → 步态与折返 → 战斧巡航** to keep riding from its current position. [Animated preview](assets/design/walklight-actions/tomahawk-cruise.gif) · [Desktop route](assets/design/walklight-tomahawk-desktop-route.png) · [Illustrated storyboard](assets/design/walklight-tomahawk-storyboard.md)

</details>

<details>
<summary>Yellow-light thinking gestures and manual previews</summary>

Each thinking session starts with a fresh shuffle of these ten gestures. Each gesture plays through before the next begins. If the wait continues, eFishient reshuffles all ten, making sure two adjacent gestures differ.

| Resting its chin and blinking | Glancing up | Tapping its cheek |
| :---: | :---: | :---: |
| ![Blinking with chin in hand](assets/design/walklight-actions/blink.png) | ![Looking up in thought](assets/design/walklight-actions/glance.png) | ![Gently tapping one cheek](assets/design/walklight-actions/tap.gif) |

| Rubbing its temple | Stretching its arms | Weighing its options |
| :---: | :---: | :---: |
| ![Rubbing one temple](assets/design/walklight-actions/temple.png) | ![Relaxing the shoulders and stretching](assets/design/walklight-actions/stretch.gif) | ![Holding its palms out like a balance scale](assets/design/walklight-actions/think_balance.png) |

| Trying another angle | Untangling a thread | Folding the problem smaller |
| :---: | :---: | :---: |
| ![Tilting its head to look from another angle](assets/design/walklight-actions/think_angle.png) | ![Straightening a tangled thread](assets/design/walklight-actions/think_thread.png) | ![Folding a sheet of paper between its hands](assets/design/walklight-actions/think_fold.png) |

| Twirling twin revolvers · [Storyboard (Chinese)](assets/design/walklight-dual-revolvers-storyboard.md) |
| :---: |
| ![Walklight keeps its arms steady as it twirls both revolvers, then fires to the left and right in turn. Smoke curls from each muzzle.](assets/design/walklight-actions/think_dual_revolvers.gif) |

The right-click menu also lets you preview two more chin-in-hand poses.

| Breathing quietly | Deep in thought |
| :---: | :---: |
| ![Breathing slowly with chin in hand](assets/design/walklight-actions/waiting.png) | ![Resting its chin on one hand in thought](assets/design/walklight-actions/legacy_ponder.png) |

</details>

<details>
<summary>Putting tools away after a local or network call</summary>

| Finishing at the anvil | Signing off the radio |
| :---: | :---: |
| ![Putting the hammer away and settling into a thinking pose](assets/design/walklight-actions/settle_local.gif) | ![Putting the radio away and settling into a thinking pose](assets/design/walklight-actions/settle_network.gif) |

</details>

<details>
<summary>Bloom animations from different starting poses</summary>

When a session is permanently deleted, eFishient departs from its current pose. The seated bloom appears above. The six other starting poses are shown below. A character hammering with one hand raised uses the raised-hand departure.

| From walking | From thinking | From a raised hand |
| :---: | :---: | :---: |
| ![Blooming from a walking pose](assets/design/walklight-actions/delete_working.gif) | ![Blooming with chin in hand](assets/design/walklight-actions/delete_waiting.gif) | ![Blooming with a hand raised](assets/design/walklight-actions/delete_attention.gif) |

| From resting with lights out | From the anvil | From the radio |
| :---: | :---: | :---: |
| ![Blooming from the lights-out resting pose](assets/design/walklight-actions/delete_offline.gif) | ![Blooming at the anvil](assets/design/walklight-actions/delete_local.gif) | ![Blooming at the radio](assets/design/walklight-actions/delete_network.gif) |

</details>

## Run from source

Install the Rust MSVC toolchain, the Windows SDK, and the x64 C++ linker. From the repository root, build the desktop app and hook sender.

```powershell
cargo build --locked --manifest-path rust/Cargo.toml
```

Live mode reuses a running receiver and can launch one using the runtime from a portable package extracted to `dist/eFishient-Windows-x64/`. On a fresh checkout with Python 3.10 or later available, you can start the receiver in a separate PowerShell window.

```powershell
python -B python/efishient.py serve --source codex --follow-codex
```

Start the desktop app in live mode from the repository root.

```powershell
cargo run --locked --manifest-path rust/Cargo.toml
```

Check the receiver from another PowerShell window. A response with an empty `session_states` list means the receiver is up and currently sees no sessions. The default port is `8765`. The skill also checks the companion port `8766`.

```powershell
Invoke-RestMethod http://127.0.0.1:8765/api/state | Select-Object sessions, session_states
```

For an offline animation preview, run `cargo run --locked --manifest-path rust/Cargo.toml -- --demo`.

Run `.\rust\package.ps1` from the repository root to build `dist/eFishient-Windows-x64.zip`. For packaging prerequisites, Codex hook setup, and custom animations, see the [Rust desktop guide (in Chinese)](rust/README.md).

## Animation assets

The [asset catalog](assets/catalog.json) indexes the artwork in [assets/](assets/). To add a built-in Rust character, place its manifest and sprite atlases in `assets/packs/`, then register the manifest path in the [pack catalog](assets/packs/catalog.txt). Each character's manifest lists the atlases it uses.

After updating the eFishient sprite atlases, regenerate the gallery thumbnails from the repository root with `python rust/tools/walklight-art/preview_gallery.py`. The script requires Pillow.
