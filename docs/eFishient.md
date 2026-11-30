# eFishient · AI Agent 桌面工作指示灯

在电脑旁放一盏 USB 三色灯。红灯提醒你看结果或处理确认，黄灯表示等待，绿灯表示工具正在干活。第一步用浏览器验证灯语，第二步把同一份状态送给实体灯。

## Python 版 Windows 桌面悬浮窗

**Windows 10 / 11 x64 便携版**：将 `eFishient-Classic-Windows-x64.zip` 整包解压，双击 `eFishient-Classic.exe`。随包的 `runtime` 目录包含 Python 和 SQLite，配置 Skill 位于 `.agents/skills/efishient-desktop`。请将解压后的文件保存在同一文件夹中。

双击解压目录里的 `eFishient-Classic.exe`。悬浮窗默认置顶，每个可见的 Codex 会话都有独立角色和标题。拖动标题栏可以换位置，点“选择会话”可以调整显示范围。再次打开程序可找回已隐藏的窗口。

会话标题显示一行，悬停可看全文。已结束的卡片静默 60 秒后自动收起，再次活动时按原来的勾选状态显示。双击 Windows 通知区域的 eFishient 图标也能找回悬浮窗。

在「更多」中开启「桌面散步（仅角色）」，每个已选会话都会成为桌面上的独立角色，头顶显示任务标题。角色起步时慢慢加速，沿桌面斜上或斜下走。换向时，路线先走平再弯向另一侧。左右折返时会减速、落脚、转身。遇到能识别的工具，它会停下做相应动作。待确认时举手，回合结束后坐下。悬停可查看完整标题，右键角色或托盘图标可选择会话、暂停动作或「切回会话列表」。

角色图已嵌入程序。请将可执行文件与 `efishient.py`、`codex_activity.py`、`agent_hooks.py` 保持在同一目录。桌面版会复用本机接收器，也可以在后台启动它。便携版优先使用随包解释器，从源码运行时需要本机 Python 3.10+。网页和悬浮窗可以同时使用。

重新编译可在项目根目录执行 `python python/desktop/build.py`，生成 `python/eFishient-Classic.exe`。构建使用系统 .NET Framework C# 编译器、Node.js 和 Pillow。

### 在 Windows 11 锁屏上看走走灯

右键桌面角色或托盘图标，在「锁屏状态卡」里点「安装锁屏小组件…」，安装后勾选「发布所选会话数量」。点「打开 Windows 锁屏设置…」，在「小组件 → 添加小组件」中选择 **eFishient · Codex 状态**。本地开发版 MSIX 第一次安装会触发 Windows 管理员确认。共享默认关闭，随时可以取消勾选。[微软锁屏设置说明](https://support.microsoft.com/en-us/windows/experience/personalization/customize-the-lock-screen-in-windows) · [微软本地 MSIX 安装说明](https://learn.microsoft.com/en-us/windows/msix/package/unsigned-package)

锁屏上是一张小尺寸系统卡片。它按所选会话显示待确认、执行、思考与已结束的数量，角色优先提示审批。当执行中的工具都能识别为同一类别时，角色举锤或操作收发机。系统决定卡片的刷新时机，桌面漫游动画留在解锁后的界面。卡片只读取当前用户本地的状态摘要，标题、会话 ID 和审批内容保留在桌面。若 Windows 设置里没有「添加小组件」，请检查系统和 Windows Web 体验包更新。

本地侧载的小组件还需要 Windows 开发人员模式。若组件已经安装，但选择器没有「eFishient」，请先检查这项整机设置。安装助手的 `-CheckOnly` 会分别列出 `Registered` 和 `DeveloperMode`，以便区分安装与可发现性。[微软小组件分发说明](https://github.com/microsoft/WindowsAppSDK-Samples/tree/main/Samples/Widgets#widgetprovider-app-distribution)

从项目根目录运行 `python -B python/desktop/package.py`，输出为 `dist/eFishient-Classic-Windows-x64.zip`。打包器会下载并校验固定版本的官方嵌入式运行时；已有对应 ZIP 时可以用 `--runtime-zip` 指定本地文件离线打包。

每个角色有四款前进步态：自然步、背手巡街、摆臂赶路、抬靴探步。每开始一段普通行走就从本会话的四款中抽取一款。四款走完再重新洗牌，前后两段避开同款。斜走、折返和悬停后续走都保持当前步态。每款有 60 个行走姿势，桌面散步按实际移动距离和各款步幅推进。在[五态动画预览](assets/classic/走走灯-五态动画.html)里可逐款查看。修改原画后，在装有 Pillow 和 NumPy 的环境运行 `python concepts/source/build_animation.py` 重新生成图集，再编译桌面版。

黄灯时角色站在原地。起初托腮眨眼、抬眼思索，持续约 15 秒后偶尔轻点脸颊，约 45 秒后会抬手揉太阳穴，等到约 90 秒还会松肩伸臂。每次动作结束都回到托腮姿势。不同会话的小动作会稍微错开。打开[黄灯动作预览](http://127.0.0.1:8765/assets/classic/走走灯-五态动画.html#thinking)，可以点选这五个片段。

绿灯期间，角色会一直做当前工具对应的动作。终端命令和文件读写让它反复挥锤，火星从砧上的落点飞出。网页搜索和抓取让它反复操作收发机，绿色信号向前发出，金色回波沿原路收回。铁砧和天线都摆在角色面前，随各自的朝向变化。工具类别改变时，角色随下一次状态更新换道具。

类别来自 Codex 报出的工具名或工具类型。普通工作时角色亮绿灯走路。部分桌面调用先只报统一入口 `exec`，此时角色继续走，卡片显示「工具执行中」。收到明确的本地或网络类别后，角色才停下打铁或收发。

打铁一轮约 1.67 秒，收发一轮约 2.40 秒。工具一直运行就一圈接一圈；工具结束并回到思考时，只播完当前一圈，让火星落尽或回波收拢，再淡入黄灯。首次看到工具时即使只剩「刚完成」事件，也会播放一轮。每个会话独立计时，收到待确认事件立即切红灯举手，回合结束或离线也会立即显示。[持续打铁预览](assets/classic/走走灯-五态动画.html#long-local) · [持续收发预览](assets/classic/走走灯-五态动画.html#long-network)

## 灯语与判定

| 灯的表现 | 状态 | 看到它意味着什么 |
|---|---|---|
| 红灯常亮 | 停止 · `stopped` | 收到本轮完成、失败或已知中断事件，可以回来看结果。 |
| 红灯慢闪 | 待确认 · `attention` | 至少一个会话发出了审批或提问。查看 Agent 界面，处理后由接入端更新。 |
| 黄灯常亮 | 思考或等待 · `waiting` | 回合已开始，目前没有已知工具在执行。包括模型生成、等待响应及两次工具之间的时间。 |
| 绿灯常亮 | 工具活动 · `working` | 已收到工具调用开始，尚未收齐结束事件。例如读写文件、运行测试。 |
| 三灯全灭 | 无有效状态 · `offline` | 尚未接入、会话已过期或设备失联。只有收到停止事件才会以红灯报告停止。 |

一次典型工作流是 **提交需求（黄）→ 运行测试（绿）→ 请求批准（红闪）→ 回到模型汇总（黄）→ 本轮结束（红常亮）**。能提供“批准并开始执行”事件的适配器，还可在红闪与黄灯之间显示绿灯。黄灯表示可观测的等待区间，无法证明模型内部此刻正在推理。

**多个会话共用一盏 USB 实体灯时，优先级为待确认 > 工具活动 > 思考或等待 > 已停止。** 有会话申请权限时，实体灯会优先闪红。软件面板上的每座灯始终显示各自会话的状态。

## 先让软件灯跑起来

**只想体验灯语**，直接双击同目录的 `eFishient.html`，点选状态。**要跟随真实 Agent 或测试实体灯**，从浏览器打开本地接收器地址。此时页面默认显示实时状态，也可以切换到手动演示。

第一版以 **Windows 10/11、PowerShell、Python 3.10+ 和 Edge 或 Chrome** 为运行环境。软件灯只用 Python 标准库。以下 Python 命令从包含 `efishient.py` 的目录执行。从源码运行时，先在项目根目录执行 `cd python`。硬件固件在项目根目录的 `firmware/`。

```powershell
python efishient.py serve
```

在浏览器打开 [本机软件灯](http://127.0.0.1:8765/)，保持上面的终端运行。在第二个 PowerShell 中逐条发送下列事件，每条之间留一两秒看灯变化。

```powershell
python efishient.py send begin
python efishient.py send tool_start --tool tests --call t1
python efishient.py send attention --tool tests --call t1
python efishient.py send resume --tool tests --call t1
python efishient.py send tool_end --tool tests --call t1
python efishient.py send end
python efishient.py send detach
```

预期顺序是 **黄 → 绿 → 红闪 → 绿 → 黄 → 红常亮 → 熄灭**。这里的 `resume` 由测试者显式发送，表示测试者已经应答。实际 Agent 能否报告这个瞬间，取决于它提供的接口。按 Ctrl+C 停止接收器。

**数据流**

```text
Codex / Claude Code 的 Hook      其他 Agent 的 SDK 回调
             │                         │
             └──── 本机 HTTP 事件 ──────┘
                          ↓
               efishient.py · 会话状态
                   ├─ 浏览器软件灯
                   └─ usb_lamp.py → USB 数据线 → Pico H → 三颗 LED
```

接收器默认监听 `127.0.0.1:8765`。升级时如果该端口仍有旧版 StackLamp，桌面程序会并行启动新版到 `127.0.0.1:8766`，也可从[升级期间的本机面板](http://127.0.0.1:8766/)查看。同一套 Codex Hook 会把事件送到两者。Hook 转发来源、会话、事件和必要的调用标识。提示词、命令正文、工具结果及对话文件都不用传。状态保存在内存里，重新启动后从熄灯开始。长任务默认连续 **15 分钟**没有事件即过期。只有能确认任务仍存活的 SDK 或包装器才应主动发 `heartbeat`。已知有长时间静默编译时可用 `python efishient.py serve --ttl 3600`。

只看本机已经在工作的 Codex 会话时，用 `python efishient.py serve --source codex --follow-codex` 启动接收器。它结合本机回合索引与当前回合已经写出的调用开始、返回记录，按调用 ID 配对。原生 Hook 继续报告审批和结束事件。某些工具到返回时才公开类别，此时面板短暂标为「工具刚完成」。桌面版连接旧接收器时，会使用随包解释器在本机补读运行状态。若要略过负责看灯的聊天，可追加 `--exclude-session <会话 ID>`。

打开[实时面板](http://127.0.0.1:8765/#console)，每个会话都有一个带标题的「走走灯」。绿灯按工具种类打铁、收发信号或迈步。等待时亮黄灯托腮，需要确认时站住举手、红灯慢闪。收到回合结束信号后，它坐下举起对勾，红灯常亮。第五态“离线”会熄灭三盏灯，表示暂时收不到有效状态。

在“选择会话”里勾选要看的角色，浏览器会记住选择。隐藏会话只影响网页显示，接收器和 USB 实体灯仍跟踪所有会话。可切到“演示”手动试五种姿势。移动项目时请保留同目录的 `assets/classic` 资源目录。

会话标题取自本机 Codex 保存的名称。同名或尚未命名的会话可以通过 ID 区分。程序也可以读取 `GET /api/state` 的 `session_states` 数组获取逐会话状态，顶层 `state` 仍可用于驱动一盏实体灯。

## 接入 Codex、Claude Code 与其他 Agent

在软件灯验收通过后，选择自己使用的 Agent 运行一条命令。脚本会根据本机 Python 和脚本的实际绝对路径打印配置 JSON。移动目录或更换解释器后应重新生成。

```powershell
python agent_hooks.py config codex
python agent_hooks.py config claude
```

| 接入对象 | 如何启用 | 首次验证 |
|---|---|---|
| Codex 本地 CLI / 支持 Hooks 的桌面版本 | 将输出中的 `hooks` 合并到 `%USERPROFILE%\.codex\hooks.json`。使用自定义 `CODEX_HOME` 时放在其根目录。也可先用可信项目的 `.codex/hooks.json`。在 CLI 的 `/hooks` 或桌面设置的 Hooks 页审阅并信任。 | 开新回合，请它读一个本地文件。再在保留手动审批的环境中触发一次实际审批，对照界面观察红闪。本机已核对 Codex CLI `0.171.0-alpha.13.2` 的命令与 Hooks 开关。 |
| Claude Code 本地交互 CLI | 将输出中的 `hooks` 合并到项目 `.claude/settings.local.json`。要跨项目使用，改放 `%USERPROFILE%\.claude\settings.json`。 | 用 `/hooks` 检查加载项，必要时重启会话，再用同样的读文件和审批流程验证。 |

配置文件原本为空时可粘贴完整 JSON。已有配置时保留其他键，把生成的处理器追加到对应事件数组，每个事件只注册一次。脚本只打印配置，需在目标客户端启用。Hook 以观察模式运行，接收器关闭时会快速退出，审批仍由原客户端处理。[Codex Hooks](https://developers.openai.com/codex/hooks/) · [Claude Code Hooks](https://code.claude.com/docs/en/hooks) · [Claude Code 设置文件](https://code.claude.com/docs/en/settings)

| 能观测到的信号 | 灯如何响应 | 需要了解的边界 |
|---|---|---|
| 提交新回合。有支持时收到模型请求事件 | 黄 | 纯文本回答可能全程黄，结束才变红。工具间的等待也归黄。 |
| `PreToolUse`。随后 `PostToolUse` 或受支持的失败回调 | 工具发起时绿。全部工具返回后黄 | Pre 可能早于权限检查。很快的工具可能在两次显示刷新之间完成。单个工具报错后，Agent 仍可能修复并继续。 |
| `PermissionRequest`。受支持的结构化提问 | 红慢闪，优先于同会话其他工具 | 这是请求信号。其他策略可能自动应答，人工批准后也可能要等关联的工具结束才能撤销红闪。自由文本里的一句问话通常只会触发回合结束、红常亮。 |
| 主回合 `Stop`、受支持的中断或失败事件 | 红常亮。会话退出可清除 | Claude Code 的 Esc 中断可能没有 `Stop`。静默时看上次事件时间，过期会熄灯。子代理结束不能据此结束主回合。 |

Codex 的十项 Hook 包括 `SubagentStart` 和 `SubagentStop`。接收器按 `agent_id` 分别跟踪子代理的开始、工具、审批和结束。Claude Code 继续跟踪主会话。云端执行和各客户端未暴露的内置工具仍需单独核对。比如 Codex 托管网页搜索可能没有本地工具 Hook。CLI 的 Hook 也无法自动订阅另一台电脑或远程容器里的会话。Hook 或 JSON 文件需放在 Agent 实际运行的环境中。这里的环回地址要求接收器与 Agent 在同一主机网络环境。[Codex 工具覆盖范围](https://developers.openai.com/codex/hooks/) · [Claude 的 Stop 与通知事件](https://code.claude.com/docs/en/hooks#stop)

**要更精确地追踪 Codex 审批**，后续可用 App Server 做自建交互客户端，持有目标会话，按请求 ID 配对审批请求与 `serverRequest/resolved`，结合工具生命周期重算灯态。对自行启动的非交互批任务，可让包装器读取 `codex exec --json` 的 JSONL，从 `item.started` / `item.completed` 判断工具活动，从 `turn.completed` / `turn.failed` 判断停止。这两条是扩展路线，当前附带代码走 Hooks。[Codex App Server](https://developers.openai.com/codex/app-server/) · [Codex 非交互模式](https://developers.openai.com/codex/noninteractive/)

**接其他 Agent**，让其生命周期回调以 `Content-Type: application/json` 向 `POST /api/event` 发一条事件。比如启动构建工具时发送下面的数据，完成时用相同的 `turn` 与 `call` 发送 `tool_end`。会话显示结果可直接查询 `GET /api/state`。

```json
{"source":"my-agent","session":"desk-01","turn":"r1","event":"tool_start","tool":"build","call":"c1"}
```

必填字段为 `source`、`session`、`event`。每个新回合先发 `begin`，为并行调用分配不同的 `call`。可用事件还包括 `waiting`、`attention`、`resume`、`heartbeat`、`end`、`detach`。工具开始、结束都需带 `tool` 或 `call`。人工交互用同一标识成对发送 `attention` 与 `resume`。同一会话内按发生顺序发送，回合和调用标识在各自作用域内保持唯一。只有进程存活信号的工具只能可靠报告启动与退出。若要区分等待与执行，需要在工具调用处增加回调。

## 实体灯的物料与接线

推荐 **Raspberry Pi Pico H（第一代 RP2040，预焊排针）+ 三颗独立低电流 LED**。三个灯位从上到下固定为红、黄、绿，只有一色点亮。电脑通过一根 Micro-USB 数据线同时供电和发状态，板上运行 CircuitPython，初版不需要焊接。[Pico 系列与 H 型号说明](https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html)

| 物料 | 数量 | 选型和用途 |
|---|---|---|
| Raspberry Pi Pico H | 1 块 | 第一代、带排针、Micro-USB。插面包板中缝。 |
| 5 mm 低电流漫射 LED | 红、黄、绿各 1 颗 | 选在 2 mA 标注亮度的型号。绿色可选传统黄绿色。示例为 Kingbright WP7113LID / LYD / LGD。 |
| 470 Ω、1/4 W 电阻 | 3 只 | 每颗 LED 独用一只。 |
| 400 孔面包板、公对公杜邦线 | 1 块、约 4–8 根 | 固定 Pico，用公共地线回流。 |
| USB-A 或 USB-C 转 Micro-B 数据线 | 1 根 | 电脑侧接口按实物选择。线材须能传数据。 |
| 遮光隔片、漫射面罩、小外壳 | 各 1 套，可后加 | 黑色隔片隔开三格，避免串光。外壳留出 USB 口和走线空间。 |

**桌面面包板原型预留人民币 50–100 元**，作为采购规划估算，含板、灯、电阻、面包板、跳线和数据线。定制外壳、运费另计，已有线材和面包板可复用。

拔下 USB 后接线。Pico 元件面朝上，USB 插座朝上，左上角起为物理 1 脚。`GP2` 是 GPIO 名称，对应物理 **4** 脚。每一路都按“输出 → 电阻 → LED 阳极 → LED 阴极 → 公共地”的方向连接。

| 灯位 | GPIO | Pico 物理脚 | 连法 |
|---|---|---|---|
| 上 · 红 | GP2 | 4 | GP2 → 470 Ω → 红 LED 阳极 |
| 中 · 黄 | GP3 | 5 | GP3 → 470 Ω → 黄 LED 阳极 |
| 下 · 绿 | GP4 | 6 | GP4 → 470 Ω → 绿 LED 阳极 |
| 公共回路 | GND | 3，或 8 | 三颗 LED 阴极 → 面包板地排 → Pico GND |

```text
GP2 ──[470 Ω]───|>|────┐
GP3 ──[470 Ω]───|>|────┼── GND
GP4 ──[470 Ω]───|>|────┘
                A K
```

图中三路从上到下为红、黄、绿。`A` 为阳极，`K` 为阴极。三个阴极共地，三个 GPIO 各自控制一路。

LED 未剪脚时长脚通常是阳极，剪过脚可按器件数据表的封装标记判定。Pico 的 GPIO 为 **3.3 V**。以正向压降 2.0 V 的 LED 估算，单路电流为 `(3.3 − 2.0) / 470 ≈ 2.8 mA`。如果想换成更大、更亮的 12 V 或 24 V 成品塔灯，要按额定电压和电流另配电源与驱动级，保留相同上位机协议。[官方 Pico 引脚图](https://datasheets.raspberrypi.com/pico/Pico-R3-A4-Pinout.pdf) · [Pico GPIO 电平](https://circuitpython.org/board/raspberry_pi_pico/) · [参考绿色 LED 电气参数](https://www.kingbrightusa.com/images/catalog/SPEC/WP7113LGD.pdf)

## 把状态送到 USB 灯

1. **刷入固件运行环境。** 从官方板卡页下载适用于第一代 Raspberry Pi Pico 的稳定版 CircuitPython UF2。使用空白开发板，按住 BOOTSEL 插入 USB，看到 `RPI-RP2` 盘后松开，把 UF2 拖入。自动重启后会出现 `CIRCUITPY` 盘。[CircuitPython Pico 下载页](https://circuitpython.org/board/raspberry_pi_pico/)
2. **放入两份程序。** 将交付目录 `firmware` 里的 `boot.py` 和 `code.py` 复制到 `CIRCUITPY` 根目录。等待保存完成、安全弹出并重新插拔。`boot.py` 启用独立的 USB CDC 数据口，`code.py` 从该口读指令、控制 GPIO。此配置只启用一个应用串口，保留磁盘用于编辑。[CircuitPython USB CDC](https://docs.circuitpython.org/en/latest/shared-bindings/usb_cdc/)
3. **找到板子。** 在 PC 上运行下方前两条命令，对比插拔前后的端口列表，也可在设备管理器查看“端口 (COM 和 LPT)”。用实际编号替换第三条命令里的 `COM7`。第一次部署都以人工选定并成功握手的端口为准。[pySerial 端口枚举](https://pyserial.readthedocs.io/en/latest/tools.html)
4. **开始联动。** 保持 `efishient.py serve` 运行，在另一终端启动转发器。用软件版的 `send` 命令做一轮台架测试，再启用真实 Agent。在这些测试中，网页选“实时”。网页演示不会驱动实物。

```powershell
python -m pip install pyserial
python -m serial.tools.list_ports -v
python usb_lamp.py --port COM7
```

**串口协议**使用 ASCII 文本和换行符 LF。一问一答。先握手，然后约每秒发一帧完整灯态。ACK 序号用于核对回包。灯效由 Pico 本地计时，红慢闪每 0.5 秒切换一次亮灭。

| 电脑发送 | Pico 返回 | 用途 |
|---|---|---|
| `HELLO STACKLAMP/1` | `READY STACKLAMP/1` | 确认端口接的是运行对应固件的灯。 |
| `SET 1 working` | `ACK 1` | 绿灯常亮。状态名与软件灯完全一致。 |
| `SET 2 attention` | `ACK 2` | 红灯慢闪。重复发送相同状态会续期并保持闪烁节奏。 |

接收器不可达时，转发器发送 `offline`。转发器消失且板子仍有电时，固件检测串口断开即熄灯，或在最后一个有效状态帧后约 **5 秒**熄灯。USB 拔掉会直接断电。恢复连接后重新握手，发送当时最新的完整灯态。

## 从台架到桌面的验收

| 阶段 | 操作 | 通过条件 |
|---|---|---|
| 1 · 软件灯 | 双击 HTML 试五种状态，再启动服务，逐条运行七个 `send` 示例。 | 红闪、红常亮能分清。实时模式按七步顺序显示，停止服务后页面显示断联。 |
| 2 · Agent 接入 | 依次观察一次纯文本回答、一次持续数秒的工具调用、一次确认请求及回合结束。 | 用 Agent 界面对照灯色。记录该客户端能否报告批准或中断。不开审批的回合不应期待红闪。 |
| 3 · 并行会话 | A 运行两个带不同 `call` 的工具。B 请求确认。先结束 A 的一个工具，再处理 B。 | B 待确认时红闪优先。B 应答后，A 剩余工具仍令绿灯亮。最后一个活动工具结束后回黄。 |
| 4 · 硬件联调 | 逐色点亮，测各电阻两端压降并按 `I = V / 470 Ω` 估算电流。随后分别停服务、停转发器、拔线再插回。 | 同时至多亮一色，软硬件在约两个刷新周期内一致。失联熄灭，恢复后显示最新状态。 |
| 5 · 成品化 | 用三格遮光壳固定灯位，固定板卡并给 USB 线留应力释放。按日常距离和光线观察。 | 抬头即可区分三色，红闪能引起注意。确认亮度合适后再焊接到洞洞板或设计 PCB。 |

**排查顺序。** 手工事件能点亮网页而 Agent 不能，先看 Hook 是否加载、是否已信任，以及脚本路径是否仍有效。网页正确而实体灯不亮，先确认转发器握手，再检查数据线、COM 口占用、LED 极性与公共地线。看到绿灯很快转黄，可以用持续数秒的测试任务复查。

**本机实测（2026-11-29，Windows）。** 本机 Codex 的 8 项 StackLamp Hook 已启用并通过信任审阅。第一次测试中，22:18:50 Codex 停下来等用户选择，网页红灯慢闪。22:19:11 用户选择“继续”，Codex 收到答复并恢复活动。22:19:19 回合结束，红灯常亮。此次 PowerShell 未能启动，Windows 沙箱自检报告需要更新。这轮记录对应结构化人工提问，下一组记录单独验证原生工具权限审批。

**成功执行的对照。** 第二次，Codex 调用只读计算工具统计 10,464 以内的素数，工具运行 4.001 秒，期间亮绿灯。结果返回后亮黄灯，回合结束后红灯常亮。工具结果与独立计算一致，共 1,281 个素数，总和 6,268,622。以上均为北京时区的现场记录。临时会话关闭后，收到会话退出事件，灯熄灭，服务继续监听。USB 固件和串口协议已做模拟验证，具体 COM 编号、亮度和电流待实物验收。

**原生权限审批。** 第三次在 Codex 原生终端对只读工具 `prime_stats(limit=12000)` 发起单次审批。22:25:48.103 发出审批请求，灯为红慢闪。22:25:52.754 终端返回允许，22:25:52.757 工具真正开始执行。约 6 秒的执行期内一直红闪。22:25:58.759 工具返回（1,438 个素数，总和 8,034,435），22:25:59.043 灯转黄，22:26:02.198 回合结束后红灯常亮。审批前有约 0.28 秒的绿灯，来自工具调用发起。现有 Hook 能看到请求和工具结束，接收器没有收到本次“已批准”的单独事件。
