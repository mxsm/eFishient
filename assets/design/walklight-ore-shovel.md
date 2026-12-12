# 走走灯 · 一铲鱼火

走走灯往炉膛里送了一铲铁矿石，锅炉回赠了一片金鳞。

[播放高清动画](walklight-actions/ore-shovel.mp4) · [双手握铲慢放](walklight-ore-shovel-grip.mp4) · [查看 4K 分镜](walklight-ore-shovel-keys.jpg) · [查看双手握铲细节](walklight-ore-shovel-grip-details.jpg)

![走走灯铲矿入炉，火鲤跃出烟囱，金鳞落回空铲](walklight-actions/ore-shovel.gif)

## 让矿石比铲子多走一步

两肩接在黄灯下半部两侧。收铲时，握尾柄的手肘略低于肩膀。弯腰时，肩膀随灯壳前倾，手肘仍留一点弯度。手腕随前臂转动，双手在木柄上的间距保持不变。

靠近锅炉的前臂向下伸，手心朝外略向上，虎口贴着木柄。四指从杆下方弯起，拇指从近侧斜压住食指一侧。另一只手的手背朝外，指节向下扣住柄尾。铲刃进矿时，前手逐渐握紧。矿石离开铲斗后，指尖稍稍放松。

送到炉门前，前膝接住重心，铲子先停，矿石继续向前滚。四块矿石分别在 F116、F121、F125、F128 落入炭床。炉火随后蹿高，炉侧黄铜鱼徽的眼睛亮起来。

火鲤离开烟囱时，尾鳍还连着两缕火。走走灯收回空铲，刚好接住鱼身上掉下来的一片金鳞。最后一点反光跟着铲面走，渐渐熄灭。

![六个动作关键帧及对应时间](walklight-ore-shovel-keys.jpg)

## 动画节拍

高清样片为 1920 × 1080、60 fps 的无声循环，单轮 4 秒。帧号从 0 开始。上方的 GIF 为 512 × 288、25 fps 的循环预览。双手特写用跟随握点的镜头重新渲染 F030–141，画幅 1600 × 900，以三分之一速度播放，时长 5.6 秒。

| 帧段 | 动作 | 看哪里 |
| --- | --- | --- |
| F000–057 | 压低身体，贴地铲矿 | 两只黄靴踩稳，铲刃钻到矿石下方。 |
| F058–088 | 托柄起铲 | 前手向上托，后手向下压，满载的铲斗稍后跟上。 |
| F089–128 | 前送、刹铲、落矿 | 绿灯脸留在木柄上方。铲口收住，矿石翻滚落入炉内。 |
| F129–145 | 退铲，鱼徽点睛 | 火星散开，鱼眼先亮，烟囱口随后泛金。 |
| F146–197 | 炉火跃鲤 | 鱼头领着躯干画弧，分叉尾鳍最后离开烟囱。 |
| F198–239 | 金鳞回铲 | 鱼鳞脱落，F222 碰到铲面，余光消散后接回 F000。 |

## 原画和文件

[主视觉](walklight-ore-shovel-grip.png)把落矿和跃鲤画在同一个画面里，便于看清铲刃、炉门与火鲤的关系。动画把两件事错开，先看落点，再看烟囱。

![一铲鱼火主视觉](walklight-ore-shovel-grip.png)

![贴地铲矿时的双手、起铲时的后手和送铲时的前手](walklight-ore-shovel-grip-details.jpg)

分件原画包括[角色与铲子](../source/ore-shovel/actor.png)、[前后手套](../source/ore-shovel/gloves.png)和[锅炉与矿石](../source/ore-shovel/furnace.png)。动画先画远侧手掌，再画贯穿两手的木柄，最后叠上弯曲的四指和拇指。起铲时指尖向杆身收紧约两像素。[送铲帧 F110](../source/ore-shovel/grip-110.png)是主视觉的姿势参考。

原画使用内置 ImageGen 生成。[定稿提示词](../source/ore-shovel/prompts.json)记录了三张分件原画和主视觉的生成指令。早期参考图仅保留文字说明。[动画脚本](../../concepts/source/ore_shovel.cjs)控制关节、铲柄、矿石、火焰、火鲤和金鳞的运动。在 Rust 桌面版中，走走灯执行本地工具时会从「打铁与火星」「风箱炼铁」和「一铲鱼火」中随机选择。右键角色，在「本地工具动作」中选择「一铲鱼火」即可固定使用。

## 在 Windows 上复现

桌面片段 `ore_shovel_tool` 使用同一套 240 帧动作。导出时去掉样片背景，保留炉火和金鳞的光晕，按每格 256 × 152 像素、每行 15 格写入[透明图集](../packs/walklight/ore_shovel_tool.png)。[完整动画包导出说明](../../rust/README.md#从源码构建和验证)

从仓库根目录使用 Node.js 24 和 PowerShell 执行。输出写入 `dist/ore-shovel-preview`。分镜使用系统字体微软雅黑、Georgia 和 Consolas。

```powershell
$out = 'dist/ore-shovel-preview'
New-Item -ItemType Directory -Force -Path $out | Out-Null
npm install --prefix $out --no-audit --no-fund --ignore-scripts @napi-rs/canvas@1.2.1 @ffmpeg-installer/win32-x64@4.1.0
$env:NODE_PATH = (Resolve-Path "$out/node_modules").Path
$ffmpeg = (Resolve-Path "$out/node_modules/@ffmpeg-installer/win32-x64/ffmpeg.exe").Path
$scriptPath = 'concepts/source/ore_shovel.cjs'
node $scriptPath $out check
node $scriptPath $out atlas
node $scriptPath $out film $ffmpeg
node $scriptPath $out grip $ffmpeg
node $scriptPath $out board
node $scriptPath $out still 50 83 110 115 142 185 222
node $scriptPath $out proof 237 238 239 0 1 2
Push-Location -LiteralPath $out
try {
    & $ffmpeg -loglevel warning -y -i ore-shovel.mp4 -vf "fps=25,scale=512:288:flags=lanczos,palettegen=max_colors=256:reserve_transparent=1" -frames:v 1 gif-palette.png
    & $ffmpeg -loglevel warning -y -i ore-shovel.mp4 -i gif-palette.png -lavfi "fps=25,scale=512:288:flags=lanczos[v];[v][1:v]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle" -loop 0 ore-shovel.gif
} finally {
    Pop-Location
}
```
